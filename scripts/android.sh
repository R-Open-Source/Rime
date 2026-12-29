#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-android}" in
    android) targets=(android) ;;
    psp) targets=(psp) ;;
    all) targets=(android psp) ;;
    *) echo "Usage: $0 [android|psp|all]" >&2; exit 1 ;;
esac
for edition in online offline; do
    ./scripts/mobile-bindings.sh android "$edition"
done
for platform in "${targets[@]}"; do
    ./scripts/gradle.sh "$platform" :app:assembleOnlineDebug :app:assembleOfflineDebug :app:testOnlineDebugUnitTest :app:testOfflineDebugUnitTest
    find "$PWD/apps/$platform/app/build/outputs/apk" -name 'app-*-debug.apk' -print
done
