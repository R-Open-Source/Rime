"""Native login, database checks, managed S3 and sync on a disposable Reign."""

import contextlib
import json
import os
import platform
import re
import secrets
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.parse import urlencode

import tomllib

ROOT = Path(__file__).resolve().parents[1]
REIGN = Path(os.environ.get("REIGN_SOURCE", ROOT.parent / "Reign")).resolve()
BIN = Path(os.environ.get("REIGN_BIN", REIGN / "target/debug")).resolve()
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
sys.dont_write_bytecode = True
sys.path.insert(0, str(REIGN / "tests"))
import e2e
import pg
import portal
from services import HOME, exported, free_port, import_file, wait_for


@contextlib.contextmanager
def running(command, **kwargs):
    proc = subprocess.Popen(command, **kwargs)
    try:
        yield proc
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=12)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


def package(tmp):
    pack = BIN / "reign-pack"
    key = tmp / "local-test.pk8"
    platform_id = {"Darwin": "macos", "Linux": "linux"}[platform.system()]
    arch = {"aarch64": "arm64", "arm64": "arm64", "x86_64": "amd64"}[platform.machine()]
    name = f"{platform_id}-{arch}"
    if "RIME_TEST_PACKAGE" in os.environ:
        path = Path(os.environ["RIME_TEST_PACKAGE"])
        return path.with_name("publisher.pub").read_text().strip(), path.read_bytes()
    public = subprocess.check_output([pack, "keygen", "--key", key], text=True).strip()
    path = tmp / "local-test.reign"
    program = os.environ.get("RIME_TEST_SERVICE", TARGET / "debug/rime-server")
    subprocess.run(
        [
            pack,
            "pack",
            "--key",
            key,
            "--dir",
            ROOT / "server",
            "--target",
            name,
            "--binary",
            program,
            "--out",
            path,
        ],
        check=True,
    )
    # Same executable and data schema, different test-only deployment version.
    # This exercises the actual stop, snapshot, switch and rollback machinery.
    manifests = tmp / "candidate"
    manifests.mkdir()
    original = (ROOT / "server/service.toml").read_text()
    candidate = re.sub(
        r'^release = "[^"]+"', 'release = "999.0.0"', original, flags=re.MULTILINE
    )
    (manifests / "service.toml").write_text(candidate)
    (manifests / "clients.toml").write_bytes(
        (ROOT / "server/clients.toml").read_bytes()
    )
    subprocess.run(
        [
            pack,
            "pack",
            "--key",
            key,
            "--dir",
            manifests,
            "--target",
            name,
            "--binary",
            program,
            "--out",
            tmp / "candidate.reign",
        ],
        check=True,
    )
    key.unlink()
    return public, path.read_bytes()


@contextlib.contextmanager
def instance(tmp, publisher, lab):
    port = free_port()
    origin = f"http://localhost:{port}"
    env = lab.env()
    portal.configure(env, port)
    address = "route://" + env["REIGN_ROUTE_BIND"]
    directory = free_port()
    env.update(
        REIGN_SERVICE_BIND="127.0.0.1:0",
        REIGN_PUBLISHERS=publisher,
        REIGN_ROUTE_PUBLIC=address,
        REIGN_DIRECTORY_BIND=f"127.0.0.1:{directory}",
        REIGN_ROUTE_DIRECTORY=f"route://127.0.0.1:{directory}",
    )
    (tmp / "plugins").mkdir()
    (tmp / "reign.toml").write_text(
        (REIGN / "reign.toml").read_text().replace("8780", str(port))
    )
    password = secrets.token_urlsafe(25)
    reign = BIN / "reign"
    subprocess.run(
        [reign, "init"],
        text=True,
        input=password + "\n",
        cwd=tmp,
        env=env,
        stdout=subprocess.DEVNULL,
        check=True,
        timeout=30,
    )
    info = subprocess.check_output(
        [reign, "route-info", "--address", env["REIGN_ROUTE_BIND"]],
        text=True,
        env=env,
        cwd=tmp,
    )
    pin = next(
        row.split()[-1] for row in info.splitlines() if row.startswith("SHA-256 ")
    )
    assert len(pin) == 64
    # This profile is for the test administrator only. Rime sees no Portal URL.
    profile = tmp / "test.portal"
    with os.fdopen(
        os.open(profile, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "wb"
    ) as dest:
        subprocess.run(
            [
                reign,
                "portal-create",
                "rime-test",
                "--management",
                "--address",
                env["REIGN_ROUTE_BIND"],
            ],
            env=env,
            cwd=tmp,
            stdout=dest,
            check=True,
        )
    with running([reign, "serve"], cwd=tmp, env=env) as server:
        for _ in range(120):
            assert server.poll() is None
            if not subprocess.run(
                [reign, "health"],
                cwd=tmp,
                env=env,
                capture_output=True,
                check=False,
                timeout=4,
            ).returncode:
                break
            time.sleep(0.1)
        else:
            raise TimeoutError("Reign readiness")
        cmd = [BIN / "reign-portal", "--profile", profile]
        if os.getenv("RIME_TEST_TCP") == "1":
            cmd.append("--tcp")
        with running(cmd, cwd=tmp, env=env) as adapter:
            admin = e2e.Browser(origin)
            for _ in range(100):
                assert adapter.poll() is None
                try:
                    discovery = admin.call("/.well-known/oauth-authorization-server")
                    assert (
                        discovery["issuer"] == origin
                        and discovery["route_dial_address"] == env["REIGN_ROUTE_BIND"]
                    )
                    if os.getenv("RIME_TEST_TCP") == "1":
                        assert discovery["route_tcp_only"]
                    break
                except ConnectionError:
                    time.sleep(0.1)
            else:
                raise TimeoutError("Reign portal readiness")
            yield admin, admin.login("admin", password), env, password, pin


def connect_page(admin, expected):
    # The compatibility pass with 0.5.0-pre.3 uses manual pins. New hosts
    # must return links and PNGs from the real administrator UI.
    if not (REIGN / "tests/onboarding.py").is_file():
        return None
    from onboarding import LinkPage

    page = LinkPage(admin.call("/admin/connect"))
    assert page.link("server-link") == expected
    return page


def invite(tmp, env, admin):
    public = (tmp / "public").read_text().strip()
    assert re.fullmatch(r"[A-Za-z0-9_-]{43}", public)
    fixed = subprocess.run(
        [
            BIN / "reign",
            "route-invite",
            "--device-public",
            public,
            "--offline",
            "--address",
            env["REIGN_ROUTE_PUBLIC"],
        ],
        text=True,
        capture_output=True,
        check=True,
        env=env,
        cwd=tmp,
    )
    assert json.loads(fixed.stdout)["format"] == 1
    (tmp / "fixed-pin").write_text(
        next(
            row.split()[-1]
            for row in fixed.stderr.splitlines()
            if row.startswith("Pairing SHA-256 ")
        )
    )
    (tmp / "fixed").write_text(fixed.stdout)
    if (REIGN / "tests/onboarding.py").is_file():
        from onboarding import LinkPage

        values = e2e.Inputs(admin.call("/admin/connect")).values
        response = admin.call(
            "/admin/connect/invite",
            {
                "csrf": values["csrf"],
                "revision": values["revision"],
                "network": "public",
                "device_public": public,
                "days": 1,
            },
            200,
        )
        link = LinkPage(response).link("device-link")
        assert link.startswith("route://enc/") and env["REIGN_ROUTE_PUBLIC"] not in link
        (tmp / "device-link").write_text(link)
    result = subprocess.run(
        [BIN / "reign", "route-invite", "--device-public", public],
        text=True,
        capture_output=True,
        check=True,
        env=env,
        cwd=tmp,
    )
    pin = next(
        row.split()[-1]
        for row in result.stderr.splitlines()
        if row.startswith("Pairing SHA-256 ")
    )
    assert json.loads(result.stdout)["format"] == 2
    (tmp / "pin").write_text(pin)
    (tmp / "invite.tmp").write_text(result.stdout)
    (tmp / "invite.tmp").replace(tmp / "invite")
    (tmp / "public").unlink()


def data_fields(admin):
    page = admin.call("/admin/data?service=rime")
    assert "PostgreSQL · 结构 1" in page and 'id="data-refresh"' not in page
    form = e2e.Inputs(page).values
    return {key: form[key] for key in ("csrf", "service", "generation")}


def audit_checks(admin):
    records = exported(admin, "/admin/audit/download?service=rime")
    writes = [
        e for e in records if e["source"] == "service" and e["result"] == "success"
    ]
    assert {w["action"] for w in writes} >= {
        "book.register",
        "library.import",
        "progress.write",
        "book.rename",
        "book.delete",
        "book.restore",
        "bookmark.write",
        "note.write",
    }
    assert any(
        e["action"] == "book.rename" and e["result"] == "denied" for e in records
    )
    write = next(e for e in writes if e["action"] == "library.import")
    assert write["target"] == "block.put"
    query = urlencode({"request": write["request_id"], "service": "rime"})
    trace = exported(admin, "/admin/logs/download?" + query)
    assert {row["source"] for row in trace} >= {"route", "sdk"}
    assert all(row["request_id"] == write["request_id"] for row in trace)
    assert any(
        row["actor"] == write["actor"] and row["elapsed_ms"] is not None
        for row in trace
    )
    logs = exported(admin, "/admin/logs/download?service=rime")
    report = json.dumps([records, logs], ensure_ascii=False)
    for private in (
        "备份后的新书名",
        "恢复时保留本地书签",
        "等风来",
        "这里有一棵老树",
        "读完以后",
        "access_token",
        "refresh_token",
    ):
        assert private not in report
    print(
        "Verified SDK and Route logs, linked business audit and content exclusion",
        flush=True,
    )


def check(tmp):
    publisher, payload = package(tmp)
    with pg.Lab() as lab:
        run_env = dict(os.environ, RIME_TEST_POSTGRES=lab.url())
        subprocess.run(
            [
                "cargo",
                "test",
                "--locked",
                "-p",
                "rime-server",
                "--",
                "--ignored",
                "--exact",
                "tests::managed_database",
            ],
            cwd=ROOT,
            env=run_env,
            check=True,
        )
        lab.new_database()
        with instance(tmp, publisher, lab) as context:
            exercise(tmp, payload, *context)


def exercise(tmp, payload, admin, csrf, host, admin_password, pin):
    import_file(admin, csrf, payload[:-1] + bytes([payload[-1] ^ 1]), status=400)
    ticket = import_file(admin, csrf, payload)
    preview = admin.call(f"{HOME}?preview={ticket}")
    fields = e2e.Inputs(preview).values
    assert fields["service"] == "rime"
    # Reign 0.5.1-pre.2 may expose a QUIC peer IP and port per operation.
    # A personal library needs only the authenticated user and space.
    operations = tomllib.loads((ROOT / "server/service.toml").read_text())["operations"]
    assert operations and all(not op.get("udp_source", False) for op in operations)
    assert "QUIC 来源 IP" not in preview
    admin.call(HOME + "/action", dict(fields, action="install"), 303)
    wait_for(admin, lambda html: "运行中" in html)
    print(
        "Verified signature rejection, installation and Route registration", flush=True
    )
    connect_page(admin, host["REIGN_ROUTE_PUBLIC"] + "#sha256=" + pin)
    password = secrets.token_urlsafe(25)
    admin.call(
        "/admin/users",
        {
            "username": "member",
            "password": password,
            "display_name": "Member",
            "role": "member",
            "csrf": csrf,
        },
        303,
    )
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith(("REIGN_", "RIME_", "RREAD_", "PG"))
    }
    env.update(
        RIME_TEST_ROUTE=host["REIGN_ROUTE_PUBLIC"],
        RIME_TEST_DIR=str(tmp),
        RIME_TEST_ADMIN=admin_password,
        RIME_TEST_MEMBER=password,
        RIME_TEST_PIN=pin,
    )
    if os.getenv("RIME_TEST_TCP") == "1":
        env["RIME_TEST_TCP"] = "1"
    if os.getenv("RIME_VISUAL_LOGIN"):
        screenshots = Path(os.environ["RIME_VISUAL_LOGIN"]).resolve()
        env["RIME_VISUAL_LOGIN"] = "1"
        subprocess.run(
            [TARGET / "debug/rime", "--check-appearance", screenshots],
            env=env,
            check=True,
            cwd=ROOT,
            timeout=120,
        )
    cmd = [
        "cargo",
        "test",
        "--locked",
        "-p",
        "rime-core",
        "--lib",
        "--features",
        "online",
        "reign::integration::sync_across_devices",
        "--",
        "--ignored",
        "--nocapture",
    ]
    if (tmp / "candidate.reign").is_file():
        env["RIME_TEST_LIFECYCLE"] = "1"
    else:
        env.pop("RIME_TEST_LIFECYCLE", None)
    with running(cmd, cwd=ROOT, env=env) as test:
        deadline = time.monotonic() + 360
        count = 0
        point = None
        pending = tmp / "public"
        while test.poll() is None:
            if time.monotonic() > deadline:
                raise TimeoutError("Rime Reign integration")
            if pending.exists():
                invite(tmp, host, admin)
                count += 1
            refresh = tmp / "republish"
            if refresh.exists():
                subprocess.run(
                    [
                        BIN / "reign",
                        "route-directory",
                        "publish",
                        "--refresh",
                        "--address",
                        host["REIGN_ROUTE_PUBLIC"],
                    ],
                    capture_output=True,
                    check=True,
                    env=host,
                    cwd=tmp,
                    timeout=25,
                )
                refresh.unlink()
            upgrade = tmp / "upgrade"
            rollback = tmp / "rollback"
            if upgrade.exists():
                code = import_file(admin, csrf, (tmp / "candidate.reign").read_bytes())
                fields = e2e.Inputs(admin.call(f"{HOME}?preview={code}")).values
                admin.call(HOME + "/action", dict(fields, action="install"), 303)
                wait_for(admin, lambda page: "999.0.0" in page and "运行中" in page)
                upgrade.unlink()
            if rollback.exists():
                fields = e2e.Inputs(admin.call(HOME)).values
                admin.call(HOME + "/action", dict(fields, action="rollback"), 303)
                wait_for(admin, lambda page: "运行中" in page and "回滚" in page)
                rollback.unlink()
            for action in ("readonly", "writable", "backup", "restore"):
                signal = tmp / action
                if not signal.exists():
                    continue
                fields = data_fields(admin)
                if action in {"readonly", "writable"}:
                    change = "/admin/data/config"
                    admin.call(change, {**fields, "value.max_book_mib": "0"}, 400)
                    admin.call(
                        change,
                        {
                            **fields,
                            "value.read_only": str(action == "readonly").lower(),
                        },
                        303,
                    )
                elif action == "backup":
                    admin.call("/admin/data/action", dict(fields, action="backup"), 303)
                else:
                    assert point is not None
                    admin.call(
                        "/admin/data/action",
                        dict(fields, action="restore", backup=point, confirm="rime"),
                        303,
                    )
                wait_for(admin, lambda page: "运行中" in page)
                if action == "backup":
                    data = admin.call("/admin/data?service=rime")
                    assert "手动" in data
                    point = e2e.Inputs(data).values["backup"]
                signal.unlink()
            time.sleep(0.05)
        assert test.returncode == 0 and count == 2, (
            "Failed or incomplete Reign exercise"
        )
    audit_checks(admin)
    page = wait_for(admin, lambda html: "运行中" in html)
    admin.call(HOME + "/action", dict(e2e.Inputs(page).values, action="stop"), 303)
    page = wait_for(admin, lambda html: "已停用" in html)
    admin.call(HOME + "/action", dict(e2e.Inputs(page).values, action="start"), 303)
    wait_for(admin, lambda html: "运行中" in html)
    print("Verified disable and clean restart", flush=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="rime-test-") as tmp:
        check(Path(tmp).resolve())
