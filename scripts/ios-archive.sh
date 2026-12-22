#!/usr/bin/env bash
# Archive locally only. Never creates/changes App Store Connect records or uploads an app.
set -euo pipefail
cd "$(dirname "$0")/.."
archive="${1:?Specify a new .xcarchive output path}"
[[ "$archive" == *.xcarchive && ! -e "$archive" ]] || { echo "Choose a new .xcarchive path" >&2; exit 2; }
sdk=$(xcrun --sdk iphoneos --show-sdk-version)
[[ ${sdk%%.*} -ge 26 ]] || { echo "Use Xcode with an iOS 26 or newer SDK" >&2; exit 1; }
args=(CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO)
if [[ -n "${RREAD_SIGNING_TEAM:-}" ]]; then
    args=(DEVELOPMENT_TEAM="$RREAD_SIGNING_TEAM")
fi
if [[ -n "${RREAD_BUILD_NUMBER:-}" ]]; then
    [[ "$RREAD_BUILD_NUMBER" =~ ^[1-9][0-9]*$ ]] || { echo "Invalid build number" >&2; exit 2; }
    args+=("CURRENT_PROJECT_VERSION=$RREAD_BUILD_NUMBER")
fi
xcodebuild -quiet -project apps/ios/rRead.xcodeproj -scheme rRead \
    -destination 'generic/platform=iOS' -configuration Release \
    -archivePath "$archive" -derivedDataPath "${RUNNER_TEMP:-target}/ios-device" \
    "${args[@]}" archive
app="$archive/Products/Applications/rRead.app"
plutil -lint "$app/Info.plist" "$app/PrivacyInfo.xcprivacy"
xcrun lipo "$app/rRead" -verify_arch arm64
python3 scripts/ios-check.py archive "$app"
if [[ -n "${RREAD_SIGNING_TEAM:-}" ]]; then
    codesign --verify --deep --strict "$app"
    echo "Local archive signed with the configured team. Check distribution signing in Organizer."
else
    echo "Unsigned verification only. This archive cannot be installed or submitted."
fi
