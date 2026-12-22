"""Exchange one verified, locally built rRead bundle on macOS. No downloads or library changes."""
import ctypes
import os
from pathlib import Path
import plistlib
import subprocess
import sys


def validate(bundle):
    if bundle.is_symlink() or bundle.name != "rRead.app" or not bundle.is_dir():
        raise SystemExit("Expected a local rRead.app directory")
    with (bundle / "Contents" / "Info.plist").open("rb") as stream:
        info = plistlib.load(stream)
    if info.get("CFBundleIdentifier") != "io.github.ayasukaran.rread" or info.get("CFBundleExecutable") != "rRead":
        raise SystemExit("Unexpected application identity")
    subprocess.run(["codesign", "--verify", "--strict", "--deep", bundle], check=True)
    return int(info["CFBundleVersion"])


def exchange(left, right):
    # Apple's RENAME_SWAP atomically exchanges two directory entries on one volume.
    rename = ctypes.CDLL(None, use_errno=True).renamex_np
    rename.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_uint]
    rename.restype = ctypes.c_int
    if rename(os.fsencode(left), os.fsencode(right), 0x2) != 0:
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error))


if __name__ == "__main__":
    source, destination = map(Path, sys.argv[1:])
    if destination.name != "rRead.app" or destination.is_symlink() or source.resolve() == destination.resolve():
        raise SystemExit("Invalid application destination")
    new_version = validate(source)
    if destination.exists():
        if new_version < validate(destination):
            raise SystemExit("Refusing to replace a newer build")
        exchange(source, destination)
        try:
            validate(destination)
        except BaseException:
            exchange(source, destination)
            raise
    else:
        source.rename(destination)
