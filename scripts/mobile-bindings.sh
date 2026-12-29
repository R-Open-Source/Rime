#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
case "$(uname -s)" in
    Darwin) host=darwin-x86_64; lib=librime_bridge.dylib ;;
    Linux) host=linux-x86_64; lib=librime_bridge.so ;;
    *) echo "Run this build on Linux or macOS" >&2; exit 1 ;;
esac
mode="${1:-android}"
edition="${2:-online}"
case "$edition" in
    online|offline) ;;
    *) echo "Expected online or offline" >&2; exit 2 ;;
esac
case "$mode" in
    android) language=kotlin; binding_features=android-updates ;;
    ios) language=swift; binding_features="" ;;
    *) echo "Usage: $0 android|ios" >&2; exit 1 ;;
esac
if [[ "$edition" == online ]]; then
    binding_features="${binding_features:+$binding_features,}online"
fi
cargo build -p rime-bridge --locked --features cli --bin uniffi-bindgen
cargo build -p rime-bridge --locked --lib --features "$binding_features"
dest="$PWD/apps/generated/$mode"
if [[ "$mode" == android ]]; then dest="$dest/$edition"; fi
mkdir -p "$dest"
if [[ "$mode" == android ]]; then
    python3 scripts/licenses.py "$edition" "$dest/assets/Licenses.txt"
else
    python3 scripts/licenses.py "$edition" "$dest/Licenses.txt"
fi
"$target/debug/uniffi-bindgen" generate --library "$target/debug/$lib" --language "$language" --no-format --out-dir "$dest"
if [[ "$mode" == android ]]; then
    sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
    ndk="${ANDROID_NDK_HOME:-$sdk/ndk/29.0.14206865}"
    tools="$ndk/toolchains/llvm/prebuilt/$host/bin"
    case "${RIME_ANDROID_TEST_ABI:-arm64-v8a}" in
        arm64-v8a) arch=aarch64; abi=arm64-v8a ;;
        x86_64) arch=x86_64; abi=x86_64 ;;
        *) echo "Unsupported Android ABI" >&2; exit 2 ;;
    esac
    triple="$arch-linux-android"
    cc="$tools/${triple}28-clang"
    test -x "$cc" || { echo "Set ANDROID_NDK_HOME to the NDK root" >&2; exit 1; }
    export ANDROID_NDK_HOME="$ndk" ANDROID_NDK_ROOT="$ndk"
    suffix="${arch}_linux_android"
    export "AR_$suffix=$tools/llvm-ar" "CC_$suffix=$cc" "CXX_$suffix=$cc++"
    upper=$(echo "$suffix" | tr '[:lower:]' '[:upper:]')
    export "CARGO_TARGET_${upper}_LINKER=$cc" "CMAKE_TOOLCHAIN_FILE_$suffix=$ndk/build/cmake/android.toolchain.cmake"
    cargo build --locked -p rime-bridge --lib --features "$binding_features" --release --target "$triple"
    mkdir -p "$dest/jniLibs/$abi"
    cp "$target/$triple/release/librime_bridge.so" "$dest/jniLibs/$abi/"
fi
