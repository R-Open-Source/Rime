#!/usr/bin/env bash
# Input directories contain binaries retrieved from the reviewed Actions run.
# Signing happens on this machine. The key is never copied into a package.
set -euo pipefail
cd "$(dirname "$0")/.."
src=${1:?Directory with service-linux-amd64, service-linux-arm64 and service-macos-arm64}
out=${2:?Destination directory}
pack=${REIGN_PACK:?Path to reign-pack from the trusted Reign release}
key=${RIME_REIGN_PUBLISHER:?Set the local publisher key path}
"${PYTHON:-python3}" -B - "$key" <<'PY'
import os, stat, sys
from pathlib import Path
key = Path(sys.argv[1])
info = key.lstat()
if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) & 0o077
        or key.resolve().is_relative_to(Path.cwd())):
    raise SystemExit("The publisher key must be a private, owner-only file outside the checkout")
PY
version=$(awk -F '"' '/^release = / {print $2}' server/service.toml)
test -n "$version"
mkdir -p "$out"
tmp=$(mktemp -d "$out/.sign.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
test ! -e "$out/publisher.pub" || { echo "Destination already has a publisher" >&2; exit 1; }
cargo build --quiet --locked -p rime-server --example verify-package
verify="${CARGO_TARGET_DIR:-target}/debug/examples/verify-package"
for platform in linux-amd64 linux-arm64 macos-arm64; do
    binary="$src/service-$platform/rime-server"
    name="rime-server-$version-$platform.reign"
    test -f "$binary" && test ! -L "$binary" && test ! -e "$out/$name" || { echo "Check input or existing output for $name" >&2; exit 1; }
    "$pack" pack --key "$key" --dir server --target "$platform" --binary "$binary" --out "$tmp/$name"
    "$verify" "$platform" "$tmp/$name" "$binary"
done
cp server/publisher.pub "$tmp/publisher.pub"
mv "$tmp/"*.reign "$tmp/publisher.pub" "$out/"
