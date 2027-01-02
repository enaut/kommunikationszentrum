#!/usr/bin/env python3
"""Create the local SolaWi user-sync webhook token."""

from __future__ import annotations

import json
import os
import secrets
import subprocess
import sys


def reducer_error(output: str) -> str | None:
    """Return a reducer error if the CLI version includes a JSON result body."""
    try:
        result = json.loads(output)
    except json.JSONDecodeError:
        return None
    if isinstance(result, list) and len(result) > 1 and result[0] == 1:
        return str(result[1])
    return None


def create_token(*, raw: bool) -> int:
    cli_root = os.environ.get("SPACETIME_ROOT_DIR", "/opt/spacetime")
    cli_config = os.environ.get("SPACETIME_CONFIG_PATH", "/demo-data/cli.toml")
    server = os.environ.get("SPACETIME_SERVER", "http://127.0.0.1:3000")
    module = os.environ.get("MODULE_NAME", "kommunikation")

    token = secrets.token_hex(32)
    hashed = subprocess.run(
        ["b3sum", "--no-names"],
        input=token,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()
    completed = subprocess.run(
        [
            "spacetime",
            f"--root-dir={cli_root}",
            "--config-path",
            cli_config,
            "call",
            "--server",
            server,
            "--yes",
            module,
            "create_webhook_token",
            hashed,
            "SolaWi demo user sync",
            '["sync-user"]',
        ],
        check=False,
        capture_output=True,
        text=True,
    )

    # SpacetimeDB 2.19's `call` command may print no body for reducers.
    # Trust its exit status, while recognizing reducer errors when a CLI
    # version does include a JSON result body.
    error = reducer_error(completed.stdout)
    if completed.returncode != 0 or error is not None:
        if completed.stdout:
            print(completed.stdout, file=sys.stderr, end="")
        if completed.stderr:
            print(completed.stderr, file=sys.stderr, end="")
        message = "SpacetimeDB rejected the SolaWi sync token creation request"
        if error:
            message += f": {error}"
        print(f"{message}.", file=sys.stderr)
        return completed.returncode or 1

    if raw:
        print(token)
    else:
        print("SolaWi demo sync token (also saved in the private local state file):")
        print(token)
    return 0


def main() -> int:
    arguments = sys.argv[1:]
    if arguments not in ([], ["--raw"]):
        print("Usage: create_sync_token.py [--raw]", file=sys.stderr)
        return 2
    return create_token(raw=arguments == ["--raw"])


if __name__ == "__main__":
    raise SystemExit(main())
