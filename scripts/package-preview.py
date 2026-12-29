"""Package release builds without user settings, books, sync credentials or signing keys."""
from pathlib import Path
import os
import platform
import re
import sys
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
TRIPLE = os.environ.get("CARGO_BUILD_TARGET", "")
if TRIPLE and TRIPLE not in {"x86_64-apple-darwin", "aarch64-apple-darwin"}:
    raise ValueError("Only native or macOS cross-target preview builds are supported")
BUILD = TARGET / TRIPLE / "release"
OUTPUT = TARGET / "preview"
VERSION = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
TAG = os.environ.get("RIME_RELEASE_TAG", (ROOT / "crates/core/PREVIEW").read_text().strip())
if not re.fullmatch(rf"v{re.escape(VERSION)}-preview\.[1-9]\d*", TAG):
    raise ValueError("Expected a preview tag matching Cargo.toml")


def package(name, files):
    dest = OUTPUT / f"{name}.zip"
    with tempfile.TemporaryDirectory(dir=OUTPUT) as work:
        staged = Path(work) / dest.name
        with zipfile.ZipFile(staged, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
            if name.startswith("Rime-"):
                archive.comment = f"Rime {TAG} {dest.name}".encode()
            for src, relative in files:
                if src.is_symlink() or not src.is_file():
                    raise ValueError(f"Expected a regular file: {src}")
                archive.write(src, relative)
            archive.write(ROOT / "LICENSE", "LICENSE")
        with zipfile.ZipFile(staged) as check:
            if check.testzip() is not None:
                raise ValueError(f"Corrupt package: {dest.name}")
        staged.replace(dest)
    print(dest)


def check_windows_app(exe):
    # The desktop binary uses the GUI subsystem. The self-hosted server
    # deliberately retains its console for foreground operation and logging.
    with exe.open("rb") as f:
        header = f.read(64)
        if len(header) != 64 or header[:2] != b"MZ":
            raise ValueError("Not a Windows executable")
        f.seek(int.from_bytes(header[60:64], "little"))
        pe = f.read(94)
        if len(pe) != 94 or pe[:6] != b"PE\x00\x00\x64\x86" or pe[92:94] != b"\x02\x00":
            raise ValueError("Expected a Windows x64 GUI reader")


def main():
    system = {"darwin": "macos", "linux": "linux", "win32": "windows"}[sys.platform]
    machine = platform.machine().lower()
    arch = {"amd64": "x86_64", "arm64": "aarch64"}.get(machine, machine)
    if TRIPLE:
        if system != "macos":
            raise ValueError("A macOS preview requires a Mac build host")
        arch = TRIPLE.split("-")[0]
    suffix = f"{system}-{arch}"
    ext = ".exe" if sys.platform == "win32" else ""
    app = BUILD / "Rime.app"
    if sys.platform == "darwin":
        # A preview never includes a signed feed or a release keychain configuration.
        paths = ["Info.plist", "MacOS/Rime", "Resources/Rime.icns", "_CodeSignature/CodeResources"]
        reader = [(app / "Contents" / path, f"Rime.app/Contents/{path}") for path in paths]
        if app.is_symlink() or {p for p in app.rglob("*") if not p.is_dir() or p.is_symlink()} != {
            p for p, _ in reader
        }:
            raise ValueError("Unexpected files in the preview application")
    else:
        reader = [(BUILD / ("rime" + ext), "rime" + ext)]
    if system == "windows":
        check_windows_app(BUILD / "rime.exe")
    if system == "linux":
        icons = ROOT / "apps" / "desktop" / "icons"
        reader.extend([
            (icons / "rime.png", "share/icons/hicolor/256x256/apps/io.github.ayasukaran.rread.png"),
            (icons / "io.github.ayasukaran.rread.desktop", "share/applications/io.github.ayasukaran.rread.desktop"),
        ])
    OUTPUT.mkdir(parents=True, exist_ok=True)
    package(f"Rime-{suffix}", reader)
    server = "rime-server" + ext
    package(f"rime-server-{suffix}", [
        (BUILD / server, server),
        (ROOT / "README.md", "README.md"),
        (ROOT / "docs/sync.md", "docs/sync.md"),
    ])


if __name__ == "__main__":
    main()
