#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-android}" in
    android) targets=(android) ;;
    psp) targets=(psp) ;;
    all) targets=(android psp) ;;
    *) echo "Usage: $0 [android|psp|all]" >&2; exit 1 ;;
esac
./scripts/mobile-bindings.sh android
for platform in "${targets[@]}"; do
    ./apps/psp/gradlew -p "apps/$platform" :app:assembleDebug :app:testDebugUnitTest
    printf '%s/apps/%s/app/build/outputs/apk/debug/app-debug.apk\n' "$PWD" "$platform"
done
