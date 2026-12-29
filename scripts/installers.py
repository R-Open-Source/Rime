"""Build native installers from the same ZIPs that the desktop updater consumes."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
EDITIONS = ("online", "offline")
PLATFORMS = ("macos-aarch64", "macos-x86_64", "windows-x86_64")


def archive_name(target, edition):
    # Older readers know these exact Online ZIP names and validate them in the ZIP comment.
    require(edition in EDITIONS, "Unexpected edition")
    return f"Rime-{'Offline-' if edition == 'offline' else ''}{target}.zip"


def installer_name(target, edition):
    require(target in PLATFORMS and edition in EDITIONS, "Unknown installer")
    ext = "-Setup.exe" if target.startswith("windows-") else ".dmg"
    return f"Rime-{edition.title()}-{target}{ext}"


MAC_FILES = {"Rime.app/Contents/" + path for path in (
    "Info.plist", "MacOS/Rime", "Resources/Rime.icns", "_CodeSignature/CodeResources"
)}
LOCATIONS = {"Rime.app": (148, 111), "Applications": (492, 111)}


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(*args, **kwargs):
    subprocess.run(args, check=True, timeout=180, **kwargs)


def download(source, tag):
    repo = os.environ["GITHUB_REPOSITORY"]
    release = json.loads(subprocess.check_output(
        ["gh", "api", f"repos/{repo}/releases/tags/{tag}"]))
    require(release["tag_name"] == tag and not release["draft"] and release["prerelease"],
            "Expected a public Preview")
    asset, = [a for a in release["assets"] if a["name"] == source.name and a["state"] == "uploaded"]
    source.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=source.parent) as temp:
        path = Path(temp) / source.name
        run("gh", "release", "download", tag, "-R", repo, "--pattern", source.name, "--dir", temp)
        require("sha256:" + digest(path) == asset["digest"], "ZIP digest mismatch")
        path.replace(source)
    print(f"Verified {source.name} {asset['digest']}")


def unpack(source, tag, folder):
    files = MAC_FILES if "macos-" in source.name else {"rime.exe"}
    with zipfile.ZipFile(source) as archive:
        require(archive.comment == f"Rime {tag} {source.name}".encode(), "Wrong tag or platform")
        require(sorted(archive.namelist()) == sorted(files | {"LICENSE"}), "Unexpected ZIP contents")
        for entry in archive.infolist():
            require(0 < entry.file_size < 256 * 1024 * 1024, "Invalid ZIP entry size")
            archive.extract(entry, folder)


def verify_mac(image, source, arch, tag, temp):
    from ds_store import DSStore
    run("hdiutil", "verify", "-quiet", image)
    mount = temp / "mounted"
    mount.mkdir()
    run("hdiutil", "attach", "-readonly", "-nobrowse", "-noautoopen", "-quiet",
        "-mountpoint", mount, image)
    try:
        require(os.readlink(mount / "Applications") == "/Applications", "Missing Applications link")
        with DSStore.open(str(mount / ".DS_Store"), "r") as store:
            for name, pos in LOCATIONS.items():
                require(tuple(store[name]["Iloc"]) == pos, "Wrong Finder icon location")
            require(store["."]["icvp"]["backgroundType"] == 2, "Missing drag-and-drop background")
        app = temp / "Applications/Rime.app"
        app.parent.mkdir()
        run("ditto", mount / "Rime.app", app)
        for file in MAC_FILES:
            require(digest(app.parent / file) == digest(source / file), f"Installed file mismatch {file}")
        binary = app / "Contents/MacOS/Rime"
        run("codesign", "--verify", "--deep", "--strict", app)
        run("lipo", binary, "-verify_arch", arch)
        info = subprocess.check_output(["plutil", "-extract", "RimeReleaseTag", "raw",
                                        app / "Contents/Info.plist"], text=True)
        require(info.strip() == tag, "Incorrect bundle version")
        if not tag.startswith("v0.1."):
            edition = subprocess.check_output(["plutil", "-extract", "RimeEdition", "raw",
                                               app / "Contents/Info.plist"], text=True).strip()
            require(f"-{edition.title()}-" in image.name, "Wrong DMG edition")
        if arch == platform.machine():
            version = subprocess.check_output([binary, "--version"], timeout=20, text=True)
            require(version.strip() == f"Rime {tag}", "Wrong installed version")
    finally:
        run("hdiutil", "detach", "-quiet", mount)


def macos(image, source, target, tag, temp):
    import dmgbuild
    app = source / "Rime.app"
    (app / "Contents/MacOS/Rime").chmod(0o755)
    dmgbuild.build_dmg(str(image), "Rime", settings={
        "format": "UDZO", "files": [str(app), str(source / "LICENSE")], "hide": ["LICENSE"],
        "icon": str(app / "Contents/Resources/Rime.icns"),
        "symlinks": {"Applications": "/Applications"}, "icon_locations": LOCATIONS,
        "window_rect": ((180, 160), (640, 256)), "background": "builtin-arrow",
        "icon_size": 112.0, "text_size": 14.0,
    })
    verify_mac(image, source, "arm64" if target == "macos-aarch64" else "x86_64", tag, temp)


def verify_windows(setup, source, tag):
    import winreg
    require(os.getenv("RUNNER_ENVIRONMENT") == "github-hosted", "Use a fresh hosted runner for Setup tests")
    app = Path(os.environ["LOCALAPPDATA"]) / "Programs/Rime"
    shortcut = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Rime.lnk"
    key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\R-Open-Source.Rime_is1"

    def installed_version():
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key, 0,
                                winreg.KEY_READ | winreg.KEY_WOW64_64KEY) as reg:
                return winreg.QueryValueEx(reg, "DisplayVersion")[0]
        except FileNotFoundError:
            return None

    require(not app.exists() and not shortcut.exists() and not installed_version(), "Expected a clean runner")
    flags = ["/VERYSILENT", "/NORESTART", "/SUPPRESSMSGBOXES"]
    marker = app / "user-file.txt"
    for lang in ("en", "zh_CN"):
        run(setup, "/SP-", "/LANG=" + lang, *flags)
        require(shortcut.is_file() and installed_version() == tag[1:], "Missing Start menu or uninstall entry")
        exe = app / "rime.exe"
        require(digest(exe) == digest(source / "rime.exe"), "Unexpected installed executable")
        require(digest(app / "LICENSE.txt") == digest(source / "LICENSE"), "Missing license")
        result = subprocess.check_output([exe, "--version"], timeout=20, text=True)
        require(result.strip() == f"Rime {tag}", "Wrong installed version")
        if not tag.startswith("v0.1."):
            edition = subprocess.check_output([exe, "--edition"], timeout=20, text=True).strip()
            require(f"-{edition.title()}-" in setup.name, "Wrong Windows edition")
        if lang == "en":
            marker.write_text("keep")
        print(f"Installed {tag} ({lang}), matching ZIP and registered in HKCU")
    run(app / "unins000.exe", *flags)
    for _ in range(100):
        if not exe.exists() and not shortcut.exists() and not installed_version():
            break
        time.sleep(0.2)
    else:
        raise SystemExit("Incomplete uninstall")
    require(marker.read_text() == "keep", "Removed unrelated data")
    marker.unlink()
    print("Uninstalled cleanly and preserved user files")


def windows(setup, source, tag, test):
    compiler = shutil.which("ISCC.exe") or Path(os.environ["ProgramFiles(x86)"]) / "Inno Setup 6/ISCC.exe"
    # Pin the matching Simplified Chinese translation from the compiler repository.
    url = ("https://raw.githubusercontent.com/jrsoftware/issrc/is-6_7_1/"
           "Files/Languages/Unofficial/ChineseSimplified.isl")
    lang = source / "ChineseSimplified.isl"
    with urllib.request.urlopen(url, timeout=30) as response:
        lang.write_bytes(response.read())
    require(digest(lang) == "7d544b9bb1d142cfa11f2e5d3cc8abe2e55f8e066c5124e3772675aa236e1278",
            "Inno Setup translation checksum mismatch")
    run(compiler, "/Q", ROOT / "scripts/windows.iss", env=dict(os.environ,
        RIME_FLAVOR=setup.name.split("-")[1], RIME_PAYLOAD=str(source), RIME_APP_VERSION=tag[1:],
        RIME_FILE_VERSION=tag[1:].replace("-preview.", "."),
        RIME_SETUP_DIR=str(setup.parent), RIME_SETUP_NAME=setup.stem))
    if test:
        verify_windows(setup, source, tag)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=PLATFORMS)
    parser.add_argument("--edition", choices=EDITIONS, default="online")
    parser.add_argument("--input", type=Path, default=ROOT / "target/preview")
    parser.add_argument("--output", type=Path, default=ROOT / "target/installers")
    parser.add_argument("--download-only", action="store_true")
    parser.add_argument("--test", action="store_true", help="Also install and uninstall on a hosted Windows runner")
    args = parser.parse_args()
    tag = os.environ.get("RIME_RELEASE_TAG", (ROOT / "crates/core/PREVIEW").read_text().strip())
    require(re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+-preview\.[1-9][0-9]*", tag), "Expected a Preview tag")
    source = args.input / archive_name(args.target, args.edition)
    if args.download_only:
        return download(source, tag)
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output.resolve()) as folder:
        temp = Path(folder)
        staged = temp / installer_name(args.target, args.edition)
        payload = temp / "payload"
        unpack(source, tag, payload)
        if args.target.startswith("macos-") and sys.platform == "darwin":
            macos(staged, payload, args.target, tag, temp)
        elif args.target == "windows-x86_64" and sys.platform == "win32":
            windows(staged, payload, tag, args.test)
        else:
            raise SystemExit("Use a native build host")
        print(f"{digest(staged)}  {staged.name}")
        staged.replace(args.output / staged.name)


if __name__ == "__main__":
    main()
