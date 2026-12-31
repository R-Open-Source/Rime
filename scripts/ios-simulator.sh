#!/usr/bin/env bash
# This script installs app builds into disposable CI simulators only.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "${GITHUB_ACTIONS:-}" == true && -n "${RUNNER_TEMP:-}" ]] || { echo "Requires a disposable GitHub runner" >&2; exit 2; }
model=${1:?iphone or ipad}
sim=$(xcrun simctl list devices available -j | python3 -c '
import json, os, re, sys
devices=json.load(sys.stdin)["devices"]
pattern = {"iphone": r"iPhone 1[456789] Pro Max$", "ipad": r"iPad Pro 13-inch|iPad Air 13-inch"}[sys.argv[1]]
required = os.environ.get("RIME_SIMULATOR_RUNTIME", "latest")
runtimes = []
for runtime in devices:
    match = re.search(r"\.iOS-(\d+(?:-\d+)*)$", runtime)
    if not match:
        continue
    version = tuple(map(int, match.group(1).split("-")))
    if required == "latest" or str(version[0]) == required:
        runtimes.append((version, runtime))
for _, runtime in sorted(runtimes, reverse=True):
    compatible=sorted((d for d in devices[runtime] if re.search(pattern,d["name"])), key=lambda x:x["name"], reverse=True)
    if compatible:
        print(compatible[0]["udid"])
        print(runtime, compatible[0]["name"], file=sys.stderr)
        break
else:
    sys.exit(f"No matching {sys.argv[1]} simulator for iOS {required}")
' "$model")
base="$RUNNER_TEMP/$model"
boot_simulator() {
    xcrun simctl boot "$sim"
    trap 'xcrun simctl shutdown "$sim" || true' EXIT
    xcrun simctl bootstatus "$sim" -b
    xcrun simctl status_bar "$sim" override --time 9:41 --batteryState charged --batteryLevel 100
}
boot_simulator
args=(-project apps/ios/Rime.xcodeproj -scheme Rime -destination "platform=iOS Simulator,id=$sim"
    -configuration Debug -parallel-testing-enabled NO -derivedDataPath "$RUNNER_TEMP/ios-simulator"
    ONLY_ACTIVE_ARCH=YES)
if [[ "${RIME_EDITION:-online}" == offline ]]; then
    args+=('INFOPLIST_KEY_NSCameraUsageDescription=' 'SWIFT_ACTIVE_COMPILATION_CONDITIONS=$(inherited) DEBUG RIME_OFFLINE')
fi
current=$(awk '/CURRENT_PROJECT_VERSION = / { print int($3); exit }' apps/ios/Rime.xcodeproj/project.pbxproj)
previous=$((current-1))
(( previous > 0 ))
# Keep CI logs small but retain the failed XCTest operation and control list.
# Full xcresult bundles stay on the disposable runner.
for attempt in 1 2; do
    if xcodebuild "${args[@]}" CURRENT_PROJECT_VERSION="$previous" -resultBundlePath "$base.xcresult" test >"$base-tests.log" 2>&1; then
        break
    fi
    # Only retry an XCTest accessibility startup failure before any test starts.
    if [[ $attempt == 1 ]] &&
        grep -Eq 'RimeUITests-Runner .*failed to initialize for UI testing.*(Timed out while loading Accessibility|Timed out waiting for AX loaded notification)' "$base-tests.log" &&
        ! grep -Eq 'Test Case |ReaderUITests\.swift:[0-9]+:|XCTAssert|BUILD FAILED' "$base-tests.log"; then
        echo "::warning::$model XCTest accessibility service did not initialize before testing. Restarting the simulator once."
        mv "$base-tests.log" "$base-startup.log"
        if [[ -d "$base.xcresult" ]]; then mv "$base.xcresult" "$base-startup.xcresult"; fi
        xcrun simctl shutdown "$sim"
        boot_simulator
        continue
    fi
    grep -E 'ReaderUITests\.swift:[0-9]+:|Rime controls|Rime slow UI query|error:|Failed to get matching snapshots' "$base-tests.log" | tail -25 || true
    tail -120 "$base-tests.log"
    if [[ -d "$base.xcresult" ]]; then
        xcrun xcresulttool get test-results summary --path "$base.xcresult" || true
    fi
    exit 1
done
grep -E 'Test Case .*passed|TEST SUCCEEDED|Rime slow UI query' "$base-tests.log" || true
xcrun xcresulttool export attachments --path "$base.xcresult" --output-path "$base-attachments"
python3 scripts/ios-check.py screens "$base-attachments" "$RUNNER_TEMP/store-screens" "$model"

bundle=io.github.ayasukaran.rread
snapshot() {
    python3 scripts/ios-check.py library "$(xcrun simctl get_app_container "$sim" "$bundle" data)"
}
version() {
    local app
    app=$(xcrun simctl get_app_container "$sim" "$bundle" app)
    plutil -extract CFBundleVersion raw "$app/Info.plist"
}
[[ $(version) == "$previous" ]]
snapshot > "$base-before.json"
xcodebuild -quiet "${args[@]}" CURRENT_PROJECT_VERSION="$current" build
xcrun simctl install "$sim" "$RUNNER_TEMP/ios-simulator/Build/Products/Debug-iphonesimulator/Rime.app"
[[ $(version) == "$current" ]]
xcrun simctl launch "$sim" "$bundle"
sleep 3
xcrun simctl terminate "$sim" "$bundle"
snapshot > "$base-after.json"
cmp "$base-before.json" "$base-after.json"
echo "$model retained originals, positions and bookmarks through reinstall"
