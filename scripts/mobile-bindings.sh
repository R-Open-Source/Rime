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
case "$mode" in
    android) language=kotlin; binding_features=android-updates ;;
    ios) language=swift; binding_features="" ;;
    *) echo "Usage: $0 android|ios" >&2; exit 1 ;;
esac
cargo build -p rime-bridge --locked --features cli --bin uniffi-bindgen
cargo build -p rime-bridge --locked --lib --features "$binding_features"
dest="$PWD/apps/generated/$mode"
mkdir -p "$dest"
"$target/debug/uniffi-bindgen" generate --library "$target/debug/$lib" --language "$language" --no-format --out-dir "$dest"
if [[ "$mode" == android ]]; then
    sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
    ndk="${ANDROID_NDK_HOME:-$sdk/ndk/29.0.14206865}"
    tools="$ndk/toolchains/llvm/prebuilt/$host/bin"
    test -x "$tools/aarch64-linux-android28-clang" || { echo "Set ANDROID_NDK_HOME to the NDK root" >&2; exit 1; }
    export ANDROID_NDK_HOME="$ndk" ANDROID_NDK_ROOT="$ndk"
    export AR_aarch64_linux_android="$tools/llvm-ar"
    export CC_aarch64_linux_android="$tools/aarch64-linux-android28-clang"
    export CXX_aarch64_linux_android="$tools/aarch64-linux-android28-clang++"
    export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
    export CMAKE_TOOLCHAIN_FILE_aarch64_linux_android="$ndk/build/cmake/android.toolchain.cmake"
    cargo build --locked -p rime-bridge --lib --features "$binding_features" --release --target aarch64-linux-android
    mkdir -p "$dest/jniLibs/arm64-v8a"
    cp "$target/aarch64-linux-android/release/librime_bridge.so" "$dest/jniLibs/arm64-v8a/"
fi
