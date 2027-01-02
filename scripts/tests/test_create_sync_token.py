from __future__ import annotations

import contextlib
import importlib.util
import io
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch


SCRIPT_PATH = Path(__file__).resolve().parents[1] / "create_sync_token.py"
SPEC = importlib.util.spec_from_file_location("create_sync_token", SCRIPT_PATH)
assert SPEC is not None and SPEC.loader is not None
create_sync_token = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(create_sync_token)


class CreateSyncTokenTests(unittest.TestCase):
    def test_accepts_successful_reducer_call_without_stdout_body(self) -> None:
        calls: list[list[str]] = []

        def run(command: list[str], **_kwargs) -> subprocess.CompletedProcess[str]:
            calls.append(command)
            if command[0] == "b3sum":
                return subprocess.CompletedProcess(command, 0, stdout="hashed-token\n", stderr="")
            return subprocess.CompletedProcess(command, 0, stdout="", stderr="unstable warning")

        output = io.StringIO()
        with (
            patch.object(create_sync_token.secrets, "token_hex", return_value="a" * 64),
            patch.object(create_sync_token.subprocess, "run", side_effect=run),
            contextlib.redirect_stdout(output),
        ):
            status = create_sync_token.create_token(raw=True)

        self.assertEqual(status, 0)
        self.assertEqual(output.getvalue(), "a" * 64 + "\n")
        self.assertIn("hashed-token", calls[1])

    def test_does_not_emit_token_when_reducer_call_fails(self) -> None:
        def run(command: list[str], **_kwargs) -> subprocess.CompletedProcess[str]:
            if command[0] == "b3sum":
                return subprocess.CompletedProcess(command, 0, stdout="hashed-token\n", stderr="")
            return subprocess.CompletedProcess(command, 1, stdout="", stderr="Unauthorized")

        output = io.StringIO()
        errors = io.StringIO()
        with (
            patch.object(create_sync_token.secrets, "token_hex", return_value="b" * 64),
            patch.object(create_sync_token.subprocess, "run", side_effect=run),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(errors),
        ):
            status = create_sync_token.create_token(raw=True)

        self.assertEqual(status, 1)
        self.assertEqual(output.getvalue(), "")
        self.assertIn("Unauthorized", errors.getvalue())
        self.assertIn("rejected", errors.getvalue())

    def test_rejects_json_reducer_error_even_if_cli_exits_zero(self) -> None:
        def run(command: list[str], **_kwargs) -> subprocess.CompletedProcess[str]:
            if command[0] == "b3sum":
                return subprocess.CompletedProcess(command, 0, stdout="hashed-token\n", stderr="")
            return subprocess.CompletedProcess(
                command,
                0,
                stdout='[1,"Unauthorized"]',
                stderr="unstable warning",
            )

        output = io.StringIO()
        errors = io.StringIO()
        with (
            patch.object(create_sync_token.secrets, "token_hex", return_value="c" * 64),
            patch.object(create_sync_token.subprocess, "run", side_effect=run),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(errors),
        ):
            status = create_sync_token.create_token(raw=True)

        self.assertEqual(status, 1)
        self.assertEqual(output.getvalue(), "")
        self.assertIn("Unauthorized", errors.getvalue())


if __name__ == "__main__":
    unittest.main()
