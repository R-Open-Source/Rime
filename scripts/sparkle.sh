#!/usr/bin/env bash
# Print the path to the pinned distribution, cached under Cargo's build directory.
set -euo pipefail
cd "$(dirname "$0")/.."
version=2.11.0
digest=34940e60a4f8a0b1c3bcbb8a6ecc15a0708b55d0b667e9a3bfc732df354bb89e
target="${CARGO_TARGET_DIR:-target}"
mkdir -p "$target"
root="$(cd "$target" && pwd)/sparkle-$version"
if [[ ! -d "$root" ]]; then
    scratch=$(mktemp -d "$root.XXXXXXXX")
    trap 'rm -rf "$scratch"' EXIT
    archive=Sparkle-$version.tar.xz
    src="https://github.com/sparkle-project/Sparkle/releases/download/$version/$archive"
    curl --fail --location --silent --show-error --retry 2 --proto '=https' "$src" -o "$scratch/$archive"
    (
        cd "$scratch"
        echo "$digest  $archive" | shasum -a 256 -c - >&2
        mkdir dist
        tar -xJf "$archive" -C dist Sparkle.framework bin LICENSE
        codesign --verify --strict --deep dist/Sparkle.framework
    )
    mv "$scratch/dist" "$root"
fi
[[ -x "$root/bin/generate_appcast" && -x "$root/bin/BinaryDelta" && -d "$root/Sparkle.framework" ]]
printf '%s\n' "$root"
