#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if ! xcrun --sdk iphoneos --show-sdk-path >/dev/null; then
    echo "Select a complete Xcode installation with the iOS SDK first." >&2
    exit 1
fi
export IPHONEOS_DEPLOYMENT_TARGET=17.0
./scripts/mobile-bindings.sh ios
case "${1:-all}" in
    device) targets=(aarch64-apple-ios) ;;
    simulator) targets=(aarch64-apple-ios-sim) ;;
    all) targets=(aarch64-apple-ios-sim aarch64-apple-ios) ;;
    *) echo "Usage: $0 [device|simulator|all]" >&2; exit 1 ;;
esac
for triple in "${targets[@]}"; do
    cargo build --locked --release -p rread-bridge --lib --target "$triple"
    dest="apps/generated/ios/$triple"
    mkdir -p "$dest"
    cp "${CARGO_TARGET_DIR:-target}/$triple/release/librread_bridge.a" "$dest/"
done
printf 'Ready: %s/apps/ios/rRead.xcodeproj\n' "$PWD"
