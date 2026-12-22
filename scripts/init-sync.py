#!/usr/bin/env python3
"""Create private connection files once, without printing credentials."""
import argparse
import json
import os
from pathlib import Path
import secrets
from urllib.parse import urlsplit


def address(value):
    try:
        url = urlsplit(value)
        # Access .port to reject malformed or out-of-range ports.
        port = url.port
        local = url.hostname in {"localhost", "127.0.0.1", "::1"}
        if (url.scheme == "https" or (url.scheme == "http" and local)) and (
            url.hostname and not url.username and not url.password
            and "@" not in url.netloc and "?" not in value and "#" not in value
            and not any(c.isspace() or not c.isprintable() for c in value)
            and port != 0 and len(value) <= 260
        ):
            return value.rstrip("/")
    except ValueError:
        pass
    raise argparse.ArgumentTypeError("请提供 HTTPS 地址或本机回环地址，不能带凭据、参数或片段")


def write_new(path, content):
    descriptor = os.open(path, os.O_CREAT | os.O_WRONLY | os.O_EXCL, 0o600)
    with os.fdopen(descriptor, "w", encoding="utf-8") as handle:
        handle.write(content)
        handle.flush()
        os.fsync(handle.fileno())


def main():
    parser = argparse.ArgumentParser(description="在当前目录初始化私人同步服务")
    parser.add_argument("server", type=address, nargs="?", default="http://127.0.0.1:8686")
    args = parser.parse_args()
    env = Path(".env")
    config = Path("sync.json")
    if any(os.path.lexists(path) for path in (env, config)):
        parser.error("已有 .env 或 sync.json，已保留原配置。请勿为重启服务重复生成密钥。")
    token = secrets.token_hex(32)
    password = secrets.token_hex(32)
    write_new(env, f"POSTGRES_PASSWORD={password}\nRREAD_TOKEN={token}\n")
    payload = json.dumps({"server": args.server, "token": token}, indent=2)
    write_new(config, payload + "\n")
    print("已创建服务端 .env 和客户端 sync.json。请保密并分别备份。")


if __name__ == "__main__":
    main()
