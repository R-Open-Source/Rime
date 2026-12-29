#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
profile=release
flags=(--release)
case "${1:-}" in
    --debug) profile=debug; flags=(--profile dev) ;;
    '') ;;
    *) echo "Usage: $0 [--debug]" >&2; exit 2 ;;
esac

# A normal local build has no feed. Never derive update settings from a sync server.
unset RIME_SPARKLE_DIR
feed="${RIME_MAC_FEED:-}"
public="${RIME_MAC_PUBLIC_KEY:-}"
if [[ -n "$feed" || -n "$public" ]]; then
    python3 - "$feed" "$public" <<'PY'
import base64, sys, urllib.parse
url = urllib.parse.urlsplit(sys.argv[1])
if (url.scheme != 'https' or not url.hostname or url.username is not None or url.password is not None
        or url.query or url.fragment or not url.path.endswith('.xml')):
    sys.exit('RIME_MAC_FEED must be an HTTPS appcast URL without credentials, query or fragment')
if len(base64.b64decode(sys.argv[2], validate=True)) != 32:
    sys.exit('RIME_MAC_PUBLIC_KEY must be a Sparkle public key')
PY
    RIME_SPARKLE_DIR=$(./scripts/sparkle.sh)
    export RIME_SPARKLE_DIR
fi

edition="${RIME_EDITION:-online}"
case "$edition" in
    online) flags+=(--features online) ;;
    offline) flags+=(--no-default-features) ;;
    *) echo "Expected online or offline" >&2; exit 2 ;;
esac
cargo build --locked -p rime "${flags[@]}"
target="${CARGO_TARGET_DIR:-target}/${CARGO_BUILD_TARGET:+$CARGO_BUILD_TARGET/}$profile"
output="${RIME_MAC_OUTPUT_DIR:-$target}"
mkdir -p "$output"
stage=$(mktemp -d "$output/.Rime.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/Rime.app"
plist="$app/Contents/Info.plist"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp apps/desktop/Info.plist "$plist"
plutil -insert RimeEdition -string "$edition" "$plist"
install -m755 "$target/rime" "$app/Contents/MacOS/Rime"
if [[ -n "${RIME_BUILD_NUMBER:-}" ]]; then
    [[ "$RIME_BUILD_NUMBER" =~ ^[1-9][0-9]*$ ]] || { echo "Invalid build number" >&2; exit 2; }
    plutil -replace CFBundleVersion -string "$RIME_BUILD_NUMBER" "$plist"
fi
if [[ -z "$feed" ]]; then
    tag="${RIME_RELEASE_TAG:-$(cat crates/core/PREVIEW)}"
    plutil -insert RimeReleaseTag -string "$tag" "$plist"
fi
icons="$stage/Rime.iconset"
mkdir "$icons"
master=apps/ios/Rime/Assets.xcassets/AppIcon.appiconset/AppIcon.png
for size in 16 32 128 256 512; do
    sips -Z "$size" "$master" --out "$icons/icon_${size}x${size}.png" >/dev/null
    sips -Z "$((size*2))" "$master" --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Rime.icns"

sign=(--force --sign "${RIME_MAC_IDENTITY:--}")
if [[ "${RIME_MAC_IDENTITY:--}" != "-" ]]; then sign+=(--options runtime --timestamp); fi
if [[ -n "$feed" ]]; then
    plutil -insert SUFeedURL -string "$feed" "$plist"
    plutil -insert SUPublicEDKey -string "$public" "$plist"
    plutil -insert SUSignedFeedFailureExpirationInterval -integer 0 "$plist"
    for field in SURequireSignedFeed SURequireFeedBundleIdentifier SUVerifyUpdateBeforeExtraction; do
        plutil -insert "$field" -bool YES "$plist"
    done
    plutil -insert SUEnableAutomaticChecks -bool YES "$plist"
    for field in SUAllowsAutomaticUpdates SUAutomaticallyUpdate SUAllowsPackageUpdates SUAllowsKeyRotationBeforeExtraction; do
        plutil -insert "$field" -bool NO "$plist"
    done
    framework="$app/Contents/Frameworks/Sparkle.framework"
    mkdir -p "$app/Contents/Frameworks"
    ditto "$RIME_SPARKLE_DIR/Sparkle.framework" "$framework"
    cp "$RIME_SPARKLE_DIR/LICENSE" "$app/Contents/Resources/Sparkle-LICENSE"
    if [[ "${RIME_MAC_IDENTITY:--}" != "-" ]]; then
        services="$framework/Versions/B"
        for component in "$services"/XPCServices/*.xpc "$services/Autoupdate" "$services/Updater.app" "$framework"; do
            codesign "${sign[@]}" "$component"
        done
    fi
fi
codesign "${sign[@]}" "$app"
codesign --verify --deep --strict "$app"
binary="$app/Contents/MacOS/Rime"
# The Intel builder can also create ARM64 bundles it cannot run. Check
# the Swift runtime path on both architectures and launch native builds.
otool -l "$binary" > "$stage/load-commands"
grep -F 'path /usr/lib/swift (offset ' "$stage/load-commands" >/dev/null || {
    echo "Missing Swift runtime search path" >&2
    exit 1
}
if [[ -z "$feed" && "$(lipo -archs "$binary")" == "$(uname -m)" ]]; then
    test "$("$binary" --edition)" = "$edition"
    test "$(env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH "$binary" --version)" = "Rime $tag" || {
        echo "The packaged reader did not start with the expected tag" >&2
        exit 1
    }
fi
python3 scripts/replace-macos-app.py "$app" "$output/Rime.app"
printf '%s\n' "$output/Rime.app"
