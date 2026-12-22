#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
profile=release
flags=(--release)
case "${1:-}" in
    --debug) profile=debug; flags=(--profile dev) ;;
    '') ;;
    *) echo "Usage: $0 [--debug]" >&2; exit 2 ;;
esac

# A normal local build has no feed. Never derive update settings from a sync server.
unset RREAD_SPARKLE_DIR
feed="${RREAD_MAC_FEED:-}"
public="${RREAD_MAC_PUBLIC_KEY:-}"
if [[ -n "$feed" || -n "$public" ]]; then
    python3 - "$feed" "$public" <<'PY'
import base64, sys, urllib.parse
url = urllib.parse.urlsplit(sys.argv[1])
if (url.scheme != 'https' or not url.hostname or url.username is not None or url.password is not None
        or url.query or url.fragment or not url.path.endswith('.xml')):
    sys.exit('RREAD_MAC_FEED must be an HTTPS appcast URL without credentials, query or fragment')
if len(base64.b64decode(sys.argv[2], validate=True)) != 32:
    sys.exit('RREAD_MAC_PUBLIC_KEY must be a Sparkle public key')
PY
    RREAD_SPARKLE_DIR=$(./scripts/sparkle.sh)
    export RREAD_SPARKLE_DIR
fi

cargo build --locked -p rread "${flags[@]}"
target="${CARGO_TARGET_DIR:-target}/$profile"
output="${RREAD_MAC_OUTPUT_DIR:-$target}"
mkdir -p "$output"
stage=$(mktemp -d "$output/.rRead.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/rRead.app"
plist="$app/Contents/Info.plist"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp apps/desktop/Info.plist "$plist"
install -m755 "$target/rread" "$app/Contents/MacOS/rRead"
if [[ -n "${RREAD_BUILD_NUMBER:-}" ]]; then
    [[ "$RREAD_BUILD_NUMBER" =~ ^[1-9][0-9]*$ ]] || { echo "Invalid build number" >&2; exit 2; }
    plutil -replace CFBundleVersion -string "$RREAD_BUILD_NUMBER" "$plist"
fi
icons="$stage/rRead.iconset"
mkdir "$icons"
master=apps/ios/rRead/Assets.xcassets/AppIcon.appiconset/AppIcon.png
for size in 16 32 128 256 512; do
    sips -Z "$size" "$master" --out "$icons/icon_${size}x${size}.png" >/dev/null
    sips -Z "$((size*2))" "$master" --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/rRead.icns"

sign=(--force --sign "${RREAD_MAC_IDENTITY:--}")
if [[ "${RREAD_MAC_IDENTITY:--}" != "-" ]]; then sign+=(--options runtime --timestamp); fi
if [[ -n "$feed" ]]; then
    plutil -insert SUFeedURL -string "$feed" "$plist"
    plutil -insert SUPublicEDKey -string "$public" "$plist"
    plutil -insert SUSignedFeedFailureExpirationInterval -integer 0 "$plist"
    for field in SURequireSignedFeed SURequireFeedBundleIdentifier SUVerifyUpdateBeforeExtraction; do
        plutil -insert "$field" -bool YES "$plist"
    done
    for field in SUEnableAutomaticChecks SUAllowsAutomaticUpdates SUAutomaticallyUpdate SUAllowsPackageUpdates SUAllowsKeyRotationBeforeExtraction; do
        plutil -insert "$field" -bool NO "$plist"
    done
    framework="$app/Contents/Frameworks/Sparkle.framework"
    mkdir -p "$app/Contents/Frameworks"
    ditto "$RREAD_SPARKLE_DIR/Sparkle.framework" "$framework"
    cp "$RREAD_SPARKLE_DIR/LICENSE" "$app/Contents/Resources/Sparkle-LICENSE"
    if [[ "${RREAD_MAC_IDENTITY:--}" != "-" ]]; then
        services="$framework/Versions/B"
        for component in "$services"/XPCServices/*.xpc "$services/Autoupdate" "$services/Updater.app" "$framework"; do
            codesign "${sign[@]}" "$component"
        done
    fi
fi
codesign "${sign[@]}" "$app"
codesign --verify --deep --strict "$app"
python3 scripts/replace-macos-app.py "$app" "$output/rRead.app"
printf '%s\n' "$output/rRead.app"
