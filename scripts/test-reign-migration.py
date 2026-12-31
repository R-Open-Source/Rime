"""Run the released v2 service, export a stopped fixture, then install v3 on a fresh Reign.
Only generated test accounts, volumes and book contents are used.
"""

import base64
import contextlib
import hashlib
import json
import os
import platform
import runpy
import secrets
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path

helpers = runpy.run_path(str(Path(__file__).with_name("test-reign.py")))
import pg
import portal
from e2e import Browser, Inputs
from services import HOME, import_file, wait_for

ROOT, REIGN, CURRENT = (helpers[k] for k in ("ROOT", "REIGN", "BIN"))
OLD = Path(os.environ["RIME_OLD_BIN"]).resolve()
OLD_REIGN = Path(os.environ["RIME_OLD_REIGN"]).resolve()
OLD_SERVER = Path(os.environ["RIME_OLD_SERVER"]).resolve()


def contents(data):
    return json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode()


def seed(folder, issuer):
    """SQLite v2 fixture including both kinds of records and an interrupted upload."""
    # Refuse to exercise a different legacy schema under an old version number.
    for expected in sorted((ROOT / "server/tests/legacy").glob("*.sql")):
        assert (
            OLD_SERVER / "migrations" / expected.name
        ).read_bytes() == expected.read_bytes()
    with contextlib.closing(sqlite3.connect(folder / "reign.sqlite3")) as db:
        (subject,) = db.execute(
            "SELECT id FROM users WHERE username='admin'"
        ).fetchone()
    key = hashlib.sha256((issuer + "\0rime\0" + subject).encode()).digest()
    space = base64.urlsafe_b64encode(key).decode().rstrip("=")
    ns = hashlib.sha256(contents([issuer, subject, space])).hexdigest()
    (path,) = (folder / "managed/services/rime").glob("*/database/service.sqlite3")
    objects = path.parents[1] / "files" / ns
    objects.mkdir(parents=True, exist_ok=True)
    with contextlib.closing(sqlite3.connect(path)) as db, db:
        assert db.execute("PRAGMA user_version").fetchone() == (2,)
        server, snapshot = db.execute("SELECT server,snapshot FROM library").fetchone()
        db.execute("INSERT INTO clocks VALUES(?,?)", (ns, 8))
        point = {"part": 1, "offset": 0}
        head = {"revision": 3, "position": point}
        source = (ROOT / "tests/fixtures/last-ferry.txt").read_bytes()
        ids = []
        for i, raw in enumerate([source, source + b"\n", b"x" * (1 << 20) + b"y"]):
            book = hashlib.sha256(raw).hexdigest()
            ids.append(book)
            (objects / (book + "-00000")).write_bytes(raw[: 1 << 20])
            meta = {
                "id": book,
                "title": "Legacy",
                "format": "txt",
                "bytes": len(raw),
                "parts": 3,
            }
            payload = {
                "meta": meta,
                "shelf": {
                    "title": "旧书",
                    "title_version": 1,
                    "trashed": i == 1,
                    "trash_version": int(i == 1),
                },
                "head": head,
                "ready": i < 2,
                "cursor": 6 + i,
            }
            db.execute(
                "INSERT INTO books VALUES(?,?,?,?,?)",
                (ns, book, 6 + i, contents(payload), min(len(raw), 1 << 20)),
            )
        for kind in ("marks", "notes"):
            uid = str(uuid.uuid4())
            entry = {"id": uid, "deleted": False}
            if kind == "marks":
                entry.update(position=point, label="旧书签")
            else:
                entry.update(
                    range={"start": point, "end": {"part": 1, "offset": 2}},
                    underline=True,
                    note="旧笔记",
                )
            db.execute(
                "INSERT INTO records VALUES(?,?,?,?,?,?)",
                (ns, ids[0], kind, uid, 0, contents(entry)),
            )
        device = str(uuid.uuid4())
        db.execute("INSERT INTO sequences VALUES(?,?,?,?)", (ns, ids[0], device, 11))
        op = str(uuid.uuid4())
        progress = {"device": device, "seq": 11, "op": op, "base": 2, "position": point}
        fingerprint = hashlib.sha256(contents([ids[0], progress])).hexdigest()
        db.execute(
            "INSERT INTO receipts VALUES(?,?,?,?,?)",
            (
                ns,
                op,
                fingerprint,
                contents({"head": head, "conflict": False}),
                int(time.time()) + 3600,
            ),
        )
    return {"server": server, "snapshot": snapshot, "ids": ids, "progress": progress}


def exercise(tmp, lab):
    port = helpers["free_port"]()
    origin = f"http://localhost:{port}"
    (tmp / "plugins").mkdir()
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith(("PG", "RIME_", "REIGN_", "ROUTE_"))
    }
    portal.configure(env, port)
    env["REIGN_SERVICE_BIND"] = "127.0.0.1:0"
    key = tmp / "test.pk8"
    env["REIGN_PUBLISHERS"] = subprocess.check_output(
        [CURRENT / "reign-pack", "keygen", "--key", key], text=True
    ).strip()
    arch = {"arm64": "arm64", "aarch64": "arm64", "x86_64": "amd64"}[platform.machine()]
    target = ("macos" if sys.platform == "darwin" else "linux") + "-" + arch
    for revision, directory, tools, binary in (
        (2, OLD_SERVER, OLD, OLD / "rime-server"),
        (3, ROOT / "server", CURRENT, helpers["TARGET"] / "debug/rime-server"),
    ):
        subprocess.run(
            [
                tools / "reign-pack",
                "pack",
                "--dir",
                directory,
                "--key",
                key,
                "--target",
                target,
                "--binary",
                binary,
                "--out",
                tmp / f"{revision}.reign",
            ],
            check=True,
        )
    key.unlink()
    password = secrets.token_urlsafe(25)
    for version, project, tools in [(2, OLD_REIGN, OLD), (3, REIGN, CURRENT)]:

        def cmd(*args, tools=tools, **kw):
            return subprocess.run(
                [tools / "reign", *args], cwd=tmp, env=env, check=True, timeout=90, **kw
            )

        (tmp / "reign.toml").write_text(
            (project / "reign.toml").read_text().replace("8780", str(port))
        )
        if version == 2:
            cmd("init", text=True, input=password + "\n", stdout=subprocess.DEVNULL)
        else:
            old = tmp / "sqlite"
            (tmp / "data").rename(old)
            sample = seed(old, origin)
            subprocess.run(
                [
                    sys.executable,
                    REIGN / "scripts/migrate-sqlite.py",
                    "--source",
                    old,
                    "--output",
                    tmp / "export",
                ],
                check=True,
            )
            env.update({k: v for k, v in lab.env().items() if k.startswith("REIGN_")})
            cmd("import-legacy", "--input", tmp / "export")
            assert (
                lab.query("SELECT count(*) FROM legacy_rows WHERE service_id='rime'")
                == "9"
            )
            assert (
                lab.query("SELECT count(*) FROM service_files WHERE service_id='rime'")
                == "3"
            )
        profile = tmp / f"admin{version}.portal"
        with os.fdopen(
            os.open(profile, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "wb"
        ) as dest:
            cmd(
                "portal-create",
                "test",
                "--management",
                "--address",
                env["REIGN_ROUTE_BIND"],
                stdout=dest,
            )
        with helpers["running"]([tools / "reign", "serve"], cwd=tmp, env=env) as host:
            for _ in range(180):
                assert host.poll() is None
                if (
                    subprocess.run(
                        [tools / "reign", "health"],
                        cwd=tmp,
                        env=env,
                        capture_output=True,
                        check=False,
                        timeout=6,
                    ).returncode
                    == 0
                ):
                    break
                time.sleep(0.1)
            else:
                raise TimeoutError("Reign startup")
            with helpers["running"](
                [tools / "reign-portal", "--profile", profile], env=env, cwd=tmp
            ) as gateway:
                admin = Browser(origin)
                for _ in range(100):
                    assert gateway.poll() is None
                    try:
                        admin.call("/.well-known/oauth-authorization-server")
                        break
                    except ConnectionError:
                        time.sleep(0.1)
                csrf = admin.login("admin", password)
                if version == 3:
                    import_file(admin, csrf, (tmp / "2.reign").read_bytes(), status=400)
                ticket = import_file(
                    admin, csrf, (tmp / f"{version}.reign").read_bytes()
                )
                attrs = Inputs(admin.call(HOME + "?preview=" + ticket)).values
                admin.call(HOME + "/action", dict(attrs, action="install"), 303)
                wait_for(admin, lambda page: "运行中" in page)
            if version == 3:
                assert (
                    lab.query(
                        "SELECT count(*) FROM legacy_rows WHERE service_id='rime'"
                    )
                    == "0"
                )
                lines = cmd(
                    "route-info",
                    "--address",
                    env["REIGN_ROUTE_BIND"],
                    text=True,
                    capture_output=True,
                ).stdout.splitlines()
                pin = next(
                    row.split()[-1] for row in lines if row.startswith("SHA-256 ")
                )
                args = dict(
                    os.environ,
                    RIME_TEST_ROUTE="route://" + env["REIGN_ROUTE_BIND"],
                    RIME_TEST_PIN=pin,
                    RIME_TEST_ADMIN=password,
                    RIME_TEST_LEGACY=contents(sample).decode(),
                )
                subprocess.run(
                    [
                        "cargo",
                        "test",
                        "--locked",
                        "-p",
                        "rime-core",
                        "--lib",
                        "--features",
                        "online",
                        "--",
                        "--exact",
                        "--ignored",
                        "reign::integration::read_migrated_library",
                        "--nocapture",
                    ],
                    env=args,
                    check=True,
                    cwd=ROOT,
                    timeout=250,
                )
                print(
                    "Verified Reign 0.4 v2 offline export, v3 import, signature, PostgreSQL and S3",
                    flush=True,
                )


if __name__ == "__main__":
    with pg.Lab() as db, tempfile.TemporaryDirectory(prefix="rime-migrate-") as tmp:
        exercise(Path(tmp).resolve(), db)
