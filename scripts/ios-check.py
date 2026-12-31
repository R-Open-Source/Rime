"""Checks for our isolated iOS verification build. Run only on CI test containers."""
import hashlib
import json
import plistlib
import shutil
import sqlite3
import subprocess
import sys
from pathlib import Path


def check(condition, message):
    if not condition:
        raise SystemExit(message)


def archive(app):
    info = plistlib.loads((app / "Info.plist").read_bytes())
    check(info["CFBundleIdentifier"] == "io.github.ayasukaran.rread", "Unexpected bundle ID")
    check(info["CFBundleDisplayName"] == "Rime" and info["CFBundleExecutable"] == "Rime", "Unexpected product name")
    check(info["CFBundleIcons"]["CFBundlePrimaryIcon"]["CFBundleIconName"] == "AppIcon", "Missing app icon")
    check(info.get("NSLocalNetworkUsageDescription"), "No local network explanation")
    check(not info.get("NSAppTransportSecurity", {}).get("NSAllowsArbitraryLoads"), "Global ATS exception")
    check((app / "Assets.car").is_file(), "No compiled assets")
    check((app / "landscapes.png").is_file(), "No stock artwork")
    privacy = plistlib.loads((app / "PrivacyInfo.xcprivacy").read_bytes())
    check(not privacy["NSPrivacyTracking"], "Unexpected tracking declaration")
    check(not privacy["NSPrivacyCollectedDataTypes"], "Check data handling disclosures")
    check(len(privacy["NSPrivacyAccessedAPITypes"]) == 4, "Missing API declarations")
    import os
    from licenses import notices
    edition = os.environ.get("RIME_EDITION", "online")
    check(bool(info.get("NSCameraUsageDescription")) == (edition == "online"), "Incorrect camera disclosure")
    check((app / "Licenses.txt").read_bytes() == notices(edition), "Unexpected license bundle")
    executable = (app / "Rime").read_bytes()
    check((b"rime:read" in executable) == (edition == "online"), "Wrong account features in iOS archive")
    check(b"RIME_UI_DOCUMENTS" not in executable, "Simulator fixture code found in Release")
    for document in Path("tests/fixtures").glob("*.txt"):
        check(not list(app.rglob(document.name)), "Unexpected test resource")
        check(document.read_bytes() not in executable, "Embedded test resource")
    print("Device archive verified", info["CFBundleShortVersionString"], info["CFBundleVersion"], info["DTSDKName"])


def library(container):
    root = container / "Library" / "Application Support" / "rRead"
    db = root / "library.sqlite3"
    check(db.is_file(), "Cannot locate the UI test library")
    # A closed library may retain WAL mode after its final checkpoint. Apple's
    # read-only SQLite cannot create missing shared-memory files in that case.
    mode = "?mode=ro" if db.with_name(db.name + "-wal").exists() else "?mode=ro&immutable=1"
    with sqlite3.connect(db.as_uri() + mode, uri=True) as connection:
        check(connection.execute("PRAGMA quick_check").fetchone() == ("ok",), "Library is corrupt")
        books = connection.execute("SELECT id,part,off FROM books ORDER BY id").fetchall()
        marks = connection.execute("SELECT book,part,off FROM marks WHERE deleted=0 ORDER BY book").fetchall()
        titles = connection.execute("SELECT book,title,trashed FROM shelf WHERE title IS NOT NULL").fetchall()
    check(len(titles) == 1 and titles[0][1].lower() == "ferry" and titles[0][2] == 0,
          "Renamed title or restore lost")
    check(len(books) == 3, "Unexpected library size")
    check(len(marks) == 1 and marks[0] in books and marks[0][1:] == (1, 0), "Bookmark or progress lost")
    for digest, _, _ in books:
        doc = (root / "originals" / digest).read_bytes()
        check(hashlib.sha256(doc).hexdigest() == digest, "Original changed")
    print(json.dumps([books, marks, titles]))


def screens(directory, output, model):
    target = output / model
    target.mkdir(parents=True, exist_ok=True)
    sizes = {"iphone": {(1320, 2868), (1290, 2796), (1260, 2736)},
             "ipad": {(2064, 2752), (2048, 2732)}}
    manifest = json.loads((directory / "manifest.json").read_text())
    attachments = [entry for test in manifest for entry in test["attachments"]]
    for scene in ["reading", "contents", "shelf"]:
        name = "Rime-" + scene
        match = [item for item in attachments if name in json.dumps(item)]
        check(len(match) == 1, f"Expected exactly one {name} attachment")
        image = directory / match[0]["exportedFileName"]
        check(image.resolve().parent == directory.resolve(), "Invalid attachment path")
        props = subprocess.check_output(["sips", "-g", "pixelWidth", "-g", "pixelHeight", "-g",
                                         "hasAlpha", "-g", "format", str(image)], text=True)
        metadata = dict(line.strip().split(": ", 1) for line in props.splitlines() if ": " in line)
        dims = int(metadata["pixelWidth"]), int(metadata["pixelHeight"])
        check(dims in sizes[model], f"Unexpected dimensions for {model} {dims}")
        check(metadata["hasAlpha"] == "no" and metadata["format"] == "jpeg", "Expected an opaque JPEG")
        shutil.copyfile(image, target / (scene + ".jpg"))
        print(name, model, dims)


if __name__ == "__main__":
    operation, path, *args = sys.argv[1:]
    if operation == "archive":
        archive(Path(path))
    elif operation == "library":
        library(Path(path))
    elif operation == "screens":
        screens(Path(path), Path(args[0]), args[1])
    else:
        raise SystemExit("Expected archive, library or screens")
