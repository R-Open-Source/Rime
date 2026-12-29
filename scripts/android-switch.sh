#!/usr/bin/env bash
# Exercise in-place installs only on the fresh, disposable Android CI emulator.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "${RUNNER_ENVIRONMENT:-}" == github-hosted && -n "${RUNNER_TEMP:-}" ]]
[[ $(adb -e get-serialno) == emulator-* ]]
source_id=$(sha256sum tests/fixtures/last-ferry.txt | cut -d' ' -f1)
apk=apps/android/app/build/outputs/apk
pkg=io.github.ayasukaran.rread
screens="$RUNNER_TEMP/android-screens"
mkdir -p "$screens"
journey() {
    local edition=$1 retained=$2 output=$3 name
    shift 3
    adb -e install -r -t "$apk/$edition/debug/app-$edition-debug.apk"
    adb -e install -r -t "$apk/androidTest/$edition/debug/app-$edition-debug-androidTest.apk"
    timeout 240 adb -e shell am instrument -w \
        -e class "$pkg.ReaderJourney" -e screenshots yes -e originalDigest "$source_id" -e verifyInstalledShelf "$retained" \
        "$pkg.test/androidx.test.runner.AndroidJUnitRunner" | tee "$RUNNER_TEMP/$output-instrument.log"
    grep -Fq 'OK (1 test)' "$RUNNER_TEMP/$output-instrument.log"
    mkdir "$screens/$output"
    for name in "$@"; do
        adb -e exec-out run-as "$pkg" cat "cache/test-$edition-$name.png" > "$screens/$output/$name.png"
        file "$screens/$output/$name.png" | grep -F 'PNG image data'
    done
}

# Gradle's connected tests uninstall their APKs. Install a fresh test pair,
# then replace both APKs twice without uninstalling or clearing the app data.
journey online no online empty account updates shelf reading actions rename removed trash
journey offline yes offline retained resumed updates
journey online yes online-restored retained resumed
