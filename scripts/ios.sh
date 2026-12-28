#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if ! xcrun --sdk iphoneos --show-sdk-path >/dev/null; then
    echo "Select a complete Xcode installation with the iOS SDK first." >&2
    exit 1
fi
export IPHONEOS_DEPLOYMENT_TARGET=17.0
./scripts/mobile-bindings.sh ios
sim=aarch64-apple-ios-sim
if [[ "$(uname -m)" == x86_64 ]]; then sim=x86_64-apple-ios; fi
case "${1:-all}" in
    device) targets=(aarch64-apple-ios) ;;
    simulator) targets=("$sim") ;;
    all) targets=("$sim" aarch64-apple-ios) ;;
    *) echo "Usage: $0 [device|simulator|all]" >&2; exit 1 ;;
esac
for triple in "${targets[@]}"; do
    cargo build --locked --release -p rime-bridge --lib --target "$triple"
    dest="apps/generated/ios/$triple"
    mkdir -p "$dest"
    cp "${CARGO_TARGET_DIR:-target}/$triple/release/librime_bridge.a" "$dest/"
done
printf 'Ready: %s/apps/ios/Rime.xcodeproj\n' "$PWD"
