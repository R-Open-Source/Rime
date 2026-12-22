#!/usr/bin/env bash
# Rehearse a signed, offline update. Never read or write a signing key in Keychain.
set -euo pipefail
cd "$(dirname "$0")/.."
scratch=$(mktemp -d "${TMPDIR:-/tmp}/rread-check.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
unset RREAD_MAC_IDENTITY
bin=$(./scripts/sparkle.sh)/bin
export RREAD_MAC_FEED=https://example.invalid/rRead/appcast.xml
export RREAD_MAC_PRIVATE_KEY_FILE="$scratch/key"
(
    umask 077
    swift - "$scratch" <<'SWIFT'
import CryptoKit
import Foundation
let dir = URL(fileURLWithPath: CommandLine.arguments[1])
let key = Curve25519.Signing.PrivateKey()
try key.rawRepresentation.base64EncodedData().write(to: dir.appendingPathComponent("key"))
try key.publicKey.rawRepresentation.base64EncodedData().write(to: dir.appendingPathComponent("public"))
SWIFT
)
RREAD_MAC_PUBLIC_KEY=$(cat "$scratch/public")
export RREAD_MAC_PUBLIC_KEY
mkdir -p "$scratch"/{first,second,rebuilt,feed,home/Library/Caches}
export RREAD_BUILD_NUMBER=2 RREAD_MAC_OUTPUT_DIR="$scratch/build"
if [[ "${RREAD_UPDATE_TEST_DEBUG:-}" == 1 ]]; then
    bundle=$(./scripts/macos.sh --debug)
else
    bundle=$(./scripts/macos.sh)
fi
ditto "$bundle" "$scratch/second/rRead.app"
first="$scratch/first/rRead.app"
second="$scratch/second/rRead.app"
rebuilt="$scratch/rebuilt/rRead.app"
ditto "$second" "$first"
if [[ $# -gt 0 ]]; then
    # Optional prior executable tests real binary differences in this isolated pair.
    install -m755 "$1" "$first/Contents/MacOS/rRead"
fi
plutil -replace CFBundleVersion -string 1 "$first/Contents/Info.plist"
plutil -replace CFBundleShortVersionString -string 0.1.0 "$first/Contents/Info.plist"
codesign --force --sign - "$first"
codesign --verify --strict --deep "$first"
otool -L "$second/Contents/MacOS/rRead" | grep -F '@rpath/Sparkle.framework'
for field in SURequireSignedFeed SUVerifyUpdateBeforeExtraction SURequireFeedBundleIdentifier; do
    [[ $(plutil -extract "$field" raw "$second/Contents/Info.plist") == true ]]
done
ditto -c -k --keepParent "$first" "$scratch/feed/rRead-1.zip"
ditto -c -k --keepParent "$second" "$scratch/feed/rRead-2.zip"
CFFIXED_USER_HOME="$scratch/home" ./scripts/macos-feed.sh "$scratch/feed" https://example.invalid/rRead/
python3 - "$scratch/feed" "$bin/sign_update" "$scratch/key" <<'PY'
from pathlib import Path
from xml.etree import ElementTree as xml
import sys, subprocess
feed, verifier, key = sys.argv[1:]
appcast = Path(feed, "appcast.xml")
tree = xml.parse(appcast)
tampered = appcast.with_name("modified.xml")
tampered.write_bytes(appcast.read_bytes().replace(b"https://example.invalid/", b"https://changed.invalid/"))
assert tampered.read_bytes() != appcast.read_bytes()
assert subprocess.run([verifier, "--ed-key-file", key, "--verify", tampered], capture_output=True).returncode != 0
ns = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"
assert tree.findtext("channel/" + ns + "bundleIdentifier") == "io.github.ayasukaran.rread"
latest = next(i for i in tree.findall("channel/item") if i.findtext(ns + "version") == "2")
full = latest.find("enclosure")
delta = latest.find(ns + "deltas/enclosure")
assert full is not None and delta is not None and delta.get(ns + "deltaFrom") == "1"
for item in [full, delta]:
    assert item.get("url").startswith("https://example.invalid/rRead/")
    name = Path(item.get("url")).name
    data = Path(feed, name)
    assert int(item.get("length")) == data.stat().st_size
    cmd = [verifier, "--ed-key-file", key, "--verify"]
    signature = item.attrib[ns + "edSignature"]
    subprocess.run([*cmd, data, signature], check=True)
    broken = data.with_suffix(".corrupt")
    broken.write_bytes(data.read_bytes()[:-1])
    result = subprocess.run([*cmd, broken, signature], capture_output=True)
    assert result.returncode != 0, "truncated package passed verification"
    print("Verified and rejected a truncated copy", name, data.stat().st_size)
assert int(delta.get("length")) < int(full.get("length"))
PY
patch=("$scratch/feed/"*.delta)
[[ ${#patch[@]} == 1 && -s "${patch[0]}" ]]
"$bin/BinaryDelta" apply "$first" "$rebuilt" "${patch[0]}"
codesign --verify --deep --strict "$rebuilt"
function compare_bundles {
    python3 - "$@" <<'PY'
import hashlib, os, stat, sys
from pathlib import Path

def tree(root):
    result = {}
    for file in root.rglob("*"):
        mode = file.lstat().st_mode
        if stat.S_ISLNK(mode):
            data = os.readlink(file)
        elif stat.S_ISREG(mode):
            data = hashlib.sha256(file.read_bytes()).hexdigest()
        else:
            assert stat.S_ISDIR(mode)
            data = None
        result[str(file.relative_to(root))] = (mode, data)
    return result

a, b = [tree(Path(p)) for p in sys.argv[1:]]
changed = [k for k in set(a) | set(b) if a.get(k) != b.get(k)]
if changed:
    sys.exit(f"Bundle differences {changed}")
print("Matched bundle entries, including modes and symlink targets", len(a))
PY
}
compare_bundles "$second" "$rebuilt"
python3 scripts/replace-macos-app.py "$rebuilt" "$first"
compare_bundles "$second" "$first"
if python3 scripts/replace-macos-app.py "$rebuilt" "$first" 2>"$scratch/downgrade"; then
    echo "Downgrade should be refused" >&2
    exit 1
fi
grep 'newer build' "$scratch/downgrade"
compare_bundles "$second" "$first"
printf 'truncated' > "$rebuilt/Contents/MacOS/rRead"
if python3 scripts/replace-macos-app.py "$rebuilt" "$first" 2>"$scratch/corrupt"; then
    echo "Damaged bundle should be refused" >&2
    exit 1
fi
compare_bundles "$second" "$first"
echo "Signed appcast, delta and full archive verified. Reconstructed bundle matches."
