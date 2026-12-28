"""Check publication guards offline, without a GitHub token or network access."""
import os
from pathlib import Path
import plistlib
import runpy
import tempfile
import unittest
from unittest.mock import patch
import zipfile

preview = runpy.run_path(str(Path(__file__).with_name("publish-preview.py")))
TAG = f"v{preview['VERSION']}-preview.1"


class PreviewTests(unittest.TestCase):
    def test_only_matching_preview_tags(self):
        self.assertEqual(preview["validate_tag"](TAG), "1")
        for tag in ["v1.0.0", "v1.2.3-beta.1", TAG + "\nlatest", TAG[:-1] + "0", "v0.0.0-preview.1"]:
            with self.assertRaises(SystemExit):
                preview["validate_tag"](tag)

    def test_branch_guard(self):
        with patch.dict(os.environ, GITHUB_REF_TYPE="branch", GITHUB_REF_NAME="feature",
                        PUBLISH="true", DEFAULT_BRANCH="main"):
            with self.assertRaises(SystemExit):
                preview["plan"]()

    def test_packages_and_extras(self):
        # Use the real archive writer and validator on small throwaway files.
        with tempfile.TemporaryDirectory() as temp:
            target = Path(temp)
            build = target / "release"
            build.mkdir()
            for item in ["rime", "rime-server", "rime.exe", "rime-server.exe"]:
                (build / item).write_bytes(b"fixture")
            # Minimal DOS and PE headers for the window subsystem check.
            pe = bytearray(64 + 94)
            pe[:2] = b"MZ"
            pe[60] = 64
            pe[64:70] = b"PE\x00\x00\x64\x86"
            pe[-2] = 3
            (build / "rime.exe").write_bytes(pe)
            bundle = build / "Rime.app" / "Contents"
            for name in ["MacOS/Rime", "Resources/Rime.icns", "_CodeSignature/CodeResources"]:
                item = bundle / name
                item.parent.mkdir(parents=True, exist_ok=True)
                item.write_bytes(b"fixture")
            (bundle / "Info.plist").write_bytes(plistlib.dumps({"CFBundleShortVersionString": preview["VERSION"]}))
            with patch.dict(os.environ, CARGO_TARGET_DIR=temp):
                writer = runpy.run_path(str(Path(__file__).with_name("package-preview.py")))
                with self.assertRaisesRegex(ValueError, "GUI reader"):
                    writer["check_windows_app"](build / "rime.exe")
                pe[-2] = 2
                (build / "rime.exe").write_bytes(pe)
                for os_name, machine in [("darwin", "arm64"), ("darwin", "x86_64"),
                                         ("linux", "aarch64"), ("linux", "x86_64"), ("win32", "AMD64")]:
                    with patch("sys.platform", os_name), patch("platform.machine", return_value=machine):
                        writer["main"]()
            output = target / "preview"
            preview["validate_archives"](output)
            file = output / "Rime-macos-aarch64.zip"
            with zipfile.ZipFile(file, "a") as archive:
                archive.writestr("sync.json", b"test")
            with self.assertRaises(SystemExit):
                preview["validate_archives"](output)
            file.unlink()
            with self.assertRaises(SystemExit):
                preview["validate_archives"](output)

    def test_publication_preserves_preview_tag_and_commit(self):
        code = preview["publish"].__globals__
        draft = {"tag_name": TAG, "target_commitish": "abc", "prerelease": True,
                 "draft": True, "assets": [], "id": 42}

        def api(path, method="GET", data=None):
            if method == "PATCH":
                self.assertEqual(path, "repos/test/rime/releases/42")
                self.assertEqual(data["tag_name"], TAG)
                self.assertEqual(data["target_commitish"], "abc")
                self.assertFalse(data["draft"])
                self.assertTrue(data["prerelease"])
                self.assertEqual(data["make_latest"], "false")
                return dict(data, html_url="https://example.invalid/release")
            if "matching-refs" in path:
                return []
            if "/commits/" in path:
                return {"sha": "abc"}
            if path.endswith("/42"):
                return draft
            return [draft]

        def upload(command, **kwargs):
            file = Path(command[command.index("--input") + 1])
            draft["assets"].append({"name": file.name, "size": file.stat().st_size,
                                     "state": "uploaded", "digest": "sha256:" + preview["checksum"](file)})

        with tempfile.TemporaryDirectory() as tmp, \
             patch.dict(os.environ, GITHUB_REPOSITORY="test/rime", GITHUB_SHA="abc",
                        REQUIRE_MOBILE="false", PREVIEW_TAG=TAG, GITHUB_REF_TYPE="branch"), \
             patch("subprocess.check_output", return_value="abc\n"), \
             patch("subprocess.run", side_effect=upload), \
             patch.dict(code, validate_archives=lambda p: None, api=api):
            for name in preview["ARCHIVES"]:
                (Path(tmp) / name).write_bytes(b"fixture")
            preview["publish"](Path(tmp))
            self.assertEqual(len(draft["assets"]), 11)

    def test_dont_publish_over_an_existing_release_or_incomplete_mobile_pair(self):
        globals_ = preview["publish"].__globals__
        metadata = {"tag_name": TAG, "target_commitish": "abc", "prerelease": True, "id": 3,
                    "draft": True, "assets": [{"name": "Rime-Android-arm64.apk"}]}
        with patch.dict(os.environ, GITHUB_REPOSITORY="test/rime", GITHUB_SHA="abc",
                        PREVIEW_TAG=TAG, GITHUB_REF_TYPE="branch"), \
             patch("subprocess.check_output", return_value="abc\n"), \
             patch.dict(globals_, validate_archives=lambda p: None):
            for release in (metadata, dict(metadata, draft=False), dict(metadata, target_commitish="other")):
                def fake_api(path):
                    if "matching-refs" in path:
                        return []
                    return [release]
                with patch.dict(globals_, api=fake_api), self.assertRaises(SystemExit):
                    preview["publish"](Path("."))


if __name__ == "__main__":
    unittest.main()
