#!/usr/bin/env python3
"""Persist a server-issued local identity for publishing and admin reducers."""

from __future__ import annotations

import json
import os
import subprocess
import sys
from urllib.error import URLError
from urllib.request import Request, urlopen


def main() -> int:
    server = os.environ.get("SPACETIME_SERVER", "http://127.0.0.1:3000").rstrip("/")
    root_dir = os.environ.get("SPACETIME_ROOT_DIR")
    config_path = os.environ.get("SPACETIME_CONFIG_PATH")
    if not root_dir or not config_path:
        print(
            "SPACETIME_ROOT_DIR and SPACETIME_CONFIG_PATH are required.",
            file=sys.stderr,
        )
        return 2

    # The CLI config contains a reusable bearer token and must stay private.
    os.umask(0o077)
    spacetime = [
        "spacetime",
        f"--root-dir={root_dir}",
        "--config-path",
        config_path,
    ]
    login_status = subprocess.run(
        [*spacetime, "login", "show"],
        check=False,
        capture_output=True,
        text=True,
    )
    login_output = login_status.stdout + login_status.stderr
    if "You are logged in" in login_output:
        print("Reusing the persisted local SpacetimeDB identity.")
        return 0
    if "You are not logged in" not in login_output:
        print(login_output.strip(), file=sys.stderr)
        print("Could not inspect the persisted SpacetimeDB login.", file=sys.stderr)
        return login_status.returncode or 1

    request = Request(f"{server}/v1/identity", data=b"", method="POST")
    try:
        with urlopen(request, timeout=10) as response:
            identity_response = json.load(response)
    except (OSError, URLError, json.JSONDecodeError) as error:
        print(
            f"Could not request a local SpacetimeDB identity: {error}",
            file=sys.stderr,
        )
        return 1

    if not isinstance(identity_response, dict):
        print("SpacetimeDB returned an invalid identity response.", file=sys.stderr)
        return 1
    token = identity_response.get("token")
    identity = identity_response.get("identity")
    if not isinstance(token, str) or not isinstance(identity, str):
        print("SpacetimeDB returned an invalid identity response.", file=sys.stderr)
        return 1

    print(f"Saving the persistent local SpacetimeDB identity {identity}.")
    return subprocess.run(
        [*spacetime, "login", "--token", token],
        check=False,
    ).returncode


if __name__ == "__main__":
    raise SystemExit(main())
