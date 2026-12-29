#!/usr/bin/env bash
# Run only on the local Preview signing host. Do not sign store uploads with this certificate.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=${1:?Choose a new directory for the four verified APKs}
key=${RIME_PREVIEW_STORE:?Supply the existing Preview keystore outside the repository}
: "${RIME_PREVIEW_PASSWORD:?Supply the Preview keystore password}"
alias_name=${RIME_PREVIEW_ALIAS:-androiddebugkey}
tools="${ANDROID_HOME:?Set ANDROID_HOME}/build-tools/${RIME_BUILD_TOOLS:-35.0.0}"
mkdir -p "$dest"
tmp=$(mktemp -d "$dest/.sign.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
for edition in online offline; do
    prefix=Rime
    if [[ "$edition" == offline ]]; then prefix=Rime-Offline; fi
    for platform in android psp; do
        label=Android
        if [[ "$platform" == psp ]]; then label=PICO-Space-Pro; fi
        package="$prefix-$label-arm64.apk"
        src="apps/$platform/app/build/outputs/apk/$edition/release/app-$edition-release-unsigned.apk"
        test -f "$src" && test ! -e "$dest/$package" || { echo "Check input or existing output for $package" >&2; exit 1; }
        "$tools/zipalign" -P 16 -f 4 "$src" "$tmp/aligned.apk"
        "$tools/apksigner" sign --ks "$key" --ks-key-alias "$alias_name" \
            --ks-pass env:RIME_PREVIEW_PASSWORD --key-pass env:RIME_PREVIEW_PASSWORD \
            --v4-signing-enabled false --out "$tmp/$package" "$tmp/aligned.apk"
        "$tools/zipalign" -c -P 16 4 "$tmp/$package"
    done
done
unset RIME_PREVIEW_PASSWORD
"${PYTHON:-python3}" -B - "$tmp" <<'PY'
import os, sys, runpy
from pathlib import Path
sys.path.insert(0, "scripts")
preview = runpy.run_path("scripts/publish-preview.py")
tag = os.getenv("RIME_RELEASE_TAG", Path("crates/core/PREVIEW").read_text().strip())
preview["validate_tag"](tag)
for name in preview["APKS"]:
    file = Path(sys.argv[1]) / name
    preview["validate_apk"](file, tag)
    print(preview["checksum"](file), name)
PY
mv "$tmp"/Rime-*.apk "$dest/"
