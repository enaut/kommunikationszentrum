#!/usr/bin/env python3
"""Scope the demo SpacetimeDB runtime's private HTTP exception to Stalwart."""

from __future__ import annotations

import ipaddress
import os
import re
import stat
import subprocess
import sys
import tomllib
from pathlib import Path

DATA_DIR = Path(os.environ.get("SPACETIME_DATA_DIR", "/demo-data/server"))
CONFIG_PATH = DATA_DIR / "config.toml"
START_MARKER = "# BEGIN kommunikation demo private JMAP access"
END_MARKER = "# END kommunikation demo private JMAP access"
RFC1918_NETWORKS = tuple(
    ipaddress.ip_network(network)
    for network in ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")
)
SPACETIME_UID = 1000
SPACETIME_GID = 1000


def private_ipv4(raw_address: str) -> ipaddress.IPv4Address:
    try:
        address = ipaddress.ip_address(raw_address)
    except ValueError as error:
        raise ValueError(f"Invalid Stalwart container address: {raw_address!r}") from error
    if not isinstance(address, ipaddress.IPv4Address) or not any(
        address in network for network in RFC1918_NETWORKS
    ):
        raise ValueError(
            f"Stalwart must have an IPv4 address in an RFC 1918 network, got {address}"
        )
    return address


def database_identity(database_name: str) -> str:
    cli_root = os.environ.get("SPACETIME_ROOT_DIR", "/opt/spacetime")
    cli_config = os.environ.get("SPACETIME_CONFIG_PATH", "/demo-data/cli.toml")
    server = os.environ.get("SPACETIME_SERVER", "http://127.0.0.1:3000")
    completed = subprocess.run(
        [
            "spacetime",
            f"--root-dir={cli_root}",
            "--config-path",
            cli_config,
            "list",
            "--server",
            server,
        ],
        capture_output=True,
        text=True,
    )
    if completed.returncode != 0:
        raise RuntimeError(
            "Could not list local SpacetimeDB databases:\n"
            f"{completed.stderr.strip() or completed.stdout.strip()}"
        )

    output = re.sub(r"\x1b\[[0-9;]*m", "", completed.stdout)
    matches = re.findall(
        rf"(?m)^\s*{re.escape(database_name)}\s*\|\s*([0-9a-f]{{64}})\s*$",
        output,
    )
    if len(matches) != 1:
        raise RuntimeError(
            f"Expected one SpacetimeDB identity for {database_name!r}; found {len(matches)}"
        )
    return matches[0]


def update_config(address: ipaddress.IPv4Address, identity: str) -> None:
    if not re.fullmatch(r"[0-9a-f]{64}", identity):
        raise ValueError("SpacetimeDB returned an invalid database identity")
    if not CONFIG_PATH.is_file():
        raise FileNotFoundError(f"SpacetimeDB config not found: {CONFIG_PATH}")

    original = CONFIG_PATH.read_text(encoding="utf-8")
    start_count = original.count(START_MARKER)
    end_count = original.count(END_MARKER)
    if start_count != end_count or start_count > 1:
        raise RuntimeError(f"Managed private-egress block is malformed in {CONFIG_PATH}")

    managed_block = (
        f"{START_MARKER}\n"
        "[[module-http.allow-private]]\n"
        f'database = "{identity}"\n'
        f'targets = ["{address}:8080"]\n'
        f"{END_MARKER}"
    )
    if start_count:
        block_pattern = re.compile(
            rf"(?ms)^{re.escape(START_MARKER)}\n.*?^{re.escape(END_MARKER)}\n?"
        )
        updated = block_pattern.sub("", original).rstrip() + "\n\n" + managed_block + "\n"
    else:
        updated = original.rstrip() + "\n\n" + managed_block + "\n"

    # Fail before touching the persistent config if the managed TOML is invalid.
    tomllib.loads(updated)
    temporary = CONFIG_PATH.with_suffix(".toml.tmp")
    temporary.write_text(updated, encoding="utf-8")
    temporary.chmod(stat.S_IMODE(CONFIG_PATH.stat().st_mode))
    # The helper runs as root, but SpacetimeDB reads this config as UID/GID 1000.
    # Keep the replacement owned by the server account or mode-600 configs fail on restart.
    os.chown(temporary, SPACETIME_UID, SPACETIME_GID)
    temporary.replace(CONFIG_PATH)


def main() -> int:
    if len(sys.argv) != 2:
        print("Usage: configure_spacetime_egress.py STALWART_IPV4", file=sys.stderr)
        return 2
    try:
        address = private_ipv4(sys.argv[1])
        identity = database_identity(os.environ.get("MODULE_NAME", "kommunikation"))
        update_config(address, identity)
    except (OSError, RuntimeError, ValueError, tomllib.TOMLDecodeError) as error:
        print(f"SpacetimeDB private-egress setup failed: {error}", file=sys.stderr)
        return 1
    print(
        "Allowed database "
        f"{identity} to reach Stalwart at {address}:8080; restart SpacetimeDB to apply."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
