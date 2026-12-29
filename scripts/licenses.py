"""Attach the license for the libraries actually linked into each edition."""
from pathlib import Path
import argparse

ROOT = Path(__file__).resolve().parents[1]


def notices(edition):
    files = ["LICENSE"]
    if edition == "online":
        files += ["ROUTE-EXCEPTION", "docs/route/UPSTREAM", "docs/route/BINARY-LICENSE",
                  "docs/route/THIRD-PARTY-NOTICES"]
    elif edition != "offline":
        raise ValueError("Unknown edition")
    return b"\n\n".join((ROOT / name).read_bytes() for name in files)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("edition", choices=["offline", "online"])
    parser.add_argument("dest", type=Path)
    args = parser.parse_args()
    args.dest.parent.mkdir(exist_ok=True, parents=True)
    args.dest.write_bytes(notices(args.edition))
