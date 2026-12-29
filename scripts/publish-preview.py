"""Publish a complete, checksum-verified Preview. Requires Python 3.11+ and gh."""

import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import tomllib
import zipfile

from installers import INSTALLERS


ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
TARGETS = {
    "macos-aarch64": "macOS · Apple 芯片",
    "macos-x86_64": "macOS · Intel",
    "windows-x86_64": "Windows · x64",
    "linux-x86_64": "Linux · x64",
    "linux-aarch64": "Linux · ARM64",
}
APKS = {
    "Rime-Android-arm64.apk": ("Android", "io.github.ayasukaran.rread"),
    "Rime-PICO-Space-Pro-arm64.apk": ("PICO Space Pro", "io.github.ayasukaran.rread.psp"),
}
# Public certificate fingerprint of the existing Preview builds.
PREVIEW_CERT = "ffa573bb76b5d290e917385e8d0e06f342371598fea3883f8d6600fd0651a92b"
ARCHIVES = {f"{app}-{t}.zip" for t in TARGETS for app in ("Rime", "rime-server")}
PACKAGES = ARCHIVES | set(INSTALLERS.values())
SUMS = "SHA256SUMS"


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def validate_tag(tag):
    match = re.fullmatch(r"v(\d+\.\d+\.\d+)-preview\.([1-9]\d*)", tag)
    require(match and match[1] == VERSION, f"Expected v{VERSION}-preview.N")
    return match[2]


def plan():
    ref = os.environ["GITHUB_REF_NAME"]
    if os.environ["GITHUB_REF_TYPE"] == "tag":
        tag = ref
    else:
        if os.getenv("PUBLISH") == "true":
            require(ref == os.environ["DEFAULT_BRANCH"], "Publish from the default branch or a Preview tag")
        number = os.getenv("NUMBER")
        tag = f"v{VERSION}-preview.{number}" if number else (ROOT / "crates/core/PREVIEW").read_text().strip()
    validate_tag(tag)
    print(f"tag={tag}")


def checksum(file):
    with file.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def validate_archives(directory, tag):
    require({f.name for f in directory.iterdir()} == PACKAGES, "Incomplete or unexpected desktop packages")
    for name in INSTALLERS.values():
        file = directory / name
        require(file.is_file() and not file.is_symlink() and file.stat().st_size > 512, f"Invalid installer {name}")
        with file.open("rb") as stream:
            if name.endswith(".dmg"):
                stream.seek(-512, 2)
                require(stream.read(4) == b"koly", f"Missing UDIF trailer in {name}")
            else:
                require(stream.read(2) == b"MZ", f"Invalid Setup header in {name}")
                stream.seek(60)
                stream.seek(int.from_bytes(stream.read(4), "little"))
                require(stream.read(4) == b"PE\0\0", f"Invalid Setup program in {name}")
    for name in sorted(ARCHIVES):
        file = directory / name
        require(file.is_file() and not file.is_symlink(), f"Invalid archive {name}")
        ext = ".exe" if "windows-" in name else ""
        expected = {"LICENSE"}
        if name.startswith("rime-server-"):
            expected.update(["rime-server" + ext, "README.md", "docs/sync.md"])
        elif "macos-" in name:
            expected.update("Rime.app/Contents/" + f for f in (
                "Info.plist", "MacOS/Rime", "Resources/Rime.icns", "_CodeSignature/CodeResources",
            ))
        else:
            expected.add("rime" + ext)
            if "linux-" in name:
                expected.update([
                    "share/icons/hicolor/256x256/apps/io.github.ayasukaran.rread.png",
                    "share/applications/io.github.ayasukaran.rread.desktop",
                ])
        with zipfile.ZipFile(file) as archive:
            if name.startswith("Rime-"):
                require(archive.comment == f"Rime {tag} {name}".encode(), f"Wrong update tag for {name}")
            require(sorted(archive.namelist()) == sorted(expected), f"Unexpected files in {name}")
            require(archive.testzip() is None and all(f.file_size for f in archive.infolist()), f"Damaged {name}")
            if name.startswith("Rime-macos-"):
                info = plistlib.loads(archive.read("Rime.app/Contents/Info.plist"))
                require(info["CFBundleShortVersionString"] == VERSION and "SUFeedURL" not in info
                        and info["RimeReleaseTag"] == tag,
                        f"Wrong version or an update feed in {name}")


def validate_apk(file, tag):
    _, package = APKS[file.name]
    sdk = Path(os.environ["ANDROID_HOME"]) / "build-tools"
    tools = max(p for p in sdk.iterdir() if re.fullmatch(r"\d+\.\d+\.\d+", p.name))
    cert = subprocess.check_output([tools / "apksigner", "verify", "--print-certs", file], text=True)
    require(re.findall(r"certificate SHA-256 digest: (\w+)", cert) == [PREVIEW_CERT],
            f"Unexpected signing certificate for {file.name}")
    output = subprocess.check_output([tools / "aapt", "dump", "badging", file], text=True)
    platform = "psp" if package.endswith(".psp") else "android"
    gradle = (ROOT / "apps" / platform / "app" / "build.gradle.kts").read_text()
    build = re.search(r"^\s*versionCode\s*=\s*(\d+)\s*$", gradle, re.MULTILINE)[1]
    require(f"package: name='{package}'" in output and f"versionName='{VERSION}'" in output
            and f"versionCode='{build}'" in output and "native-code: 'arm64-v8a'" in output
            and "application-debuggable" not in output,
            f"Wrong package, version, ABI or build type for {file.name}")
    with zipfile.ZipFile(file) as apk:
        so = apk.read("lib/arm64-v8a/librime_bridge.so")
        require(tag.encode() in so and b"/R-Open-Source/Rime/releases" in so,
                f"Missing GitHub update channel or wrong tag for {file.name}")


def release_notes(repo, tag, mobile):
    base = f"https://github.com/{repo}"
    path = ROOT / "docs" / "releases" / f"{tag}.md"
    intro = path.read_text().strip() if path.is_file() else "Rime 桌面阅读器与自托管同步服务预览版。"

    def link(name):
        return f"[{name}]({base}/releases/download/{tag}/{name})"

    lines = ["## 安装阅读器", ""]
    for platform, name in INSTALLERS.items():
        lines.append(f"- **{TARGETS[platform]}**　{link(name)}")
    lines += ["", "Mac 打开 DMG 后将 Rime 拖到「应用程序」。Windows 运行 Setup 安装到当前用户目录。",
              "已安装同版本的用户无需重装。应用内更新仍使用 ZIP。", "", intro, "",
              "## 其他下载", "", "本地阅读只需阅读器。跨设备同步时，再为自己的服务器选择对应的服务端。",
              "", "| 系统 | 阅读器与便携包 | 自托管服务端 |", "| --- | --- | --- |"]
    for platform, title in TARGETS.items():
        lines.append(f"| {title} | {link(f'Rime-{platform}.zip')} | {link(f'rime-server-{platform}.zip')} |")
    if mobile:
        for name, (label, _) in APKS.items():
            lines.append(f"| {label} · ARM64 | {link(name)} | — |")
    lines += ["", f"用 {link(SUMS)} 核对下载文件。iPhone 和 iPad 提供 [Xcode 工程和构建说明]({base}/blob/{tag}/docs/clients.md)。",
              "", "本次为 Preview。macOS 包采用临时签名，未经 Apple 公证，未接入正式更新源。Windows 包未进行代码签名。"]
    if mobile:
        lines.append("Android 和 PICO 安装包使用预览版开发证书签名，请勿用于商店分发。")
    return "\n".join(lines)


def api(path, method="GET", body=None):
    args = ["gh", "api", "--method", method, path]
    if body is not None:
        args += ["--input", "-"]
    return json.loads(subprocess.check_output(args, input=json.dumps(body).encode() if body else None))


def publish(directory):
    repo, sha, tag = (os.environ[k] for k in ("GITHUB_REPOSITORY", "GITHUB_SHA", "PREVIEW_TAG"))
    number = validate_tag(tag)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == sha,
            "Checkout differs from the requested commit")
    validate_archives(directory, tag)
    path = f"repos/{repo}/releases"
    refs = api(f"repos/{repo}/git/matching-refs/tags/{tag}")
    if any(r["ref"] == f"refs/tags/{tag}" for r in refs):
        require(api(f"repos/{repo}/commits/{tag}")["sha"] == sha, "The tag points to another commit")
    else:
        require(os.environ["GITHUB_REF_TYPE"] == "branch", "Missing source tag")
    releases = api(f"{path}?per_page=100")
    drafts = [r for r in releases if r["tag_name"] == tag]
    require(len(drafts) <= 1, "Ambiguous release")
    title = f"Rime {VERSION} Preview {number}"
    release = drafts[0] if drafts else api(path, "POST", {
        "name": title, "tag_name": tag, "target_commitish": sha, "draft": True, "prerelease": True,
    })
    require(release["draft"] and release["prerelease"] and release["target_commitish"] == sha,
            "Refusing to modify a public release or unrelated draft")
    rid = release["id"]
    assets = {a["name"]: a for a in release["assets"]}
    mobile = set(assets) & APKS.keys()
    if mobile or os.getenv("REQUIRE_MOBILE") == "true":
        require(mobile == APKS.keys(), "Both signed Preview APKs must be staged together")
    require(assets.keys() <= PACKAGES | mobile | {SUMS}, "Unexpected draft attachments")
    for name in sorted(mobile):
        with (directory / name).open("xb") as output:
            subprocess.run(["gh", "api", "-H", "Accept: application/octet-stream",
                            f"{path}/assets/{assets[name]['id']}"], stdout=output, check=True)
        validate_apk(directory / name, tag)
    hashes = {name: checksum(directory / name) for name in sorted(PACKAGES | mobile)}
    (directory / SUMS).write_text("".join(f"{value}  {name}\n" for name, value in hashes.items()))
    hashes[SUMS] = checksum(directory / SUMS)

    def verify(remote):
        for name, asset in remote.items():
            require(asset["state"] == "uploaded" and asset["size"] == (directory / name).stat().st_size
                    and asset["digest"] == "sha256:" + hashes[name], f"Release asset mismatch for {name}")

    verify(assets)
    for name in hashes.keys() - assets.keys():
        print("Uploading", name, flush=True)
        subprocess.run(["gh", "api", "--silent", "--method", "POST",
                        "-H", "Content-Type: application/octet-stream", "--input", directory / name,
                        f"https://uploads.github.com/{path}/{rid}/assets?name={name}"], check=True)
    current = api(f"{path}/{rid}")
    uploaded = {a["name"]: a for a in current["assets"]}
    require(current["draft"] and current["prerelease"] and current["tag_name"] == tag
            and current["target_commitish"] == sha and uploaded.keys() == hashes.keys(),
            "Draft changed or incomplete, leaving it unpublished")
    verify(uploaded)
    # Drafts can revert to an untagged placeholder if tag_name is omitted.
    published = api(f"{path}/{rid}", "PATCH", {
        "tag_name": tag, "target_commitish": sha,
        "name": title, "body": release_notes(repo, tag, bool(mobile)),
        "draft": False, "prerelease": True, "make_latest": "false",
    })
    require(published["prerelease"] and not published["draft"] and published["tag_name"] == tag,
            "Unexpected publication state")
    require(api(f"repos/{repo}/commits/{tag}")["sha"] == sha, "Published tag does not match build")
    print(published["html_url"])


if __name__ == "__main__":
    if sys.argv[1:] == ["plan"]:
        plan()
    elif sys.argv[1:] == ["publish"]:
        publish(ROOT / "target" / "preview")
    else:
        raise SystemExit("Usage: publish-preview.py plan|publish")
