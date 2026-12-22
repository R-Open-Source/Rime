#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
profile=release
flags=(--release)
if [[ "$*" == "--debug" ]]; then profile=debug; flags=(--profile dev); fi
cargo build --locked -p rread "${flags[@]}"
target="${CARGO_TARGET_DIR:-target}/$profile"
app="$target/rRead.app"
mkdir -p "$app/Contents/MacOS"
cp apps/desktop/Info.plist "$app/Contents/Info.plist"
install -m755 "$target/rread" "$app/Contents/MacOS/rRead"
codesign --force --sign - "$app"
codesign --verify "$app"
printf '%s\n' "$app"
