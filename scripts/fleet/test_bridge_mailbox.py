#!/usr/bin/env python3
"""Regression tests for bridge-mailbox.py usage validation order (code#22068).

Oracle: a verb whose usage error is knowable locally (ack without IDs,
an instruction post without recipients or with --reply-to, a post with blank
text) must exit 2 WITHOUT invoking `fleet secrets get`; a well-formed verb
must reach credential resolution (the fake `fleet` is invoked and the run then
fails with the credential-error exit 3). The fake fleet records every call in
$FAKE_FLEET_MARKER so the test can observe whether resolution happened.
"""

import importlib.util
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).with_name("bridge-mailbox.py")

FAKE_FLEET = """#!/bin/sh
echo "$@" >> "$FAKE_FLEET_MARKER"
exit 1
"""


class UsageBeforeCredentialsTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        bindir = Path(self.tmp.name) / "bin"
        bindir.mkdir()
        fake = bindir / "fleet"
        fake.write_text(FAKE_FLEET)
        fake.chmod(fake.stat().st_mode | stat.S_IEXEC)
        self.marker = Path(self.tmp.name) / "fleet-calls.log"
        self.env = dict(os.environ)
        self.env["PATH"] = f"{bindir}:{self.env['PATH']}"
        self.env["FAKE_FLEET_MARKER"] = str(self.marker)

    def run_cli(self, *argv):
        return subprocess.run(
            [sys.executable, str(SCRIPT), *argv],
            capture_output=True,
            text=True,
            env=self.env,
            timeout=30,
            check=False,
        )

    def fleet_calls(self):
        return self.marker.read_text() if self.marker.exists() else ""

    def test_ack_without_ids_is_usage_error_before_credentials(self):
        r = self.run_cli("ack", "--agent", "reviewer")
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertIn("ack needs --up-to ID", r.stderr)
        self.assertEqual(self.fleet_calls(), "")

    def test_instruction_without_recipients_is_usage_error_before_credentials(self):
        r = self.run_cli("post", "--agent", "reviewer", "--instruction", "do it")
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertIn("an instruction needs --to", r.stderr)
        self.assertEqual(self.fleet_calls(), "")

    def test_instruction_cannot_be_a_reply(self):
        r = self.run_cli(
            "post",
            "--agent",
            "reviewer",
            "--to",
            "claude",
            "--instruction",
            "--reply-to",
            "42",
            "do it",
        )
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertIn("an instruction cannot be a reply", r.stderr)
        self.assertEqual(self.fleet_calls(), "")

    def test_invalid_usage_never_resolves_token_or_calls_bridge(self):
        spec = importlib.util.spec_from_file_location("bridge_mailbox", SCRIPT)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)

        invalid_invocations = [
            ["ack", "--agent", "reviewer"],
            [
                "post",
                "--agent",
                "reviewer",
                "--to",
                "claude",
                "--instruction",
                "--reply-to",
                "42",
                "do it",
            ],
        ]
        for argv in invalid_invocations:
            calls = []
            module.fleet_token = lambda: calls.append("token") or "test-token"
            module.call = lambda *args, **kwargs: calls.append("bridge") or {}
            with patch.object(sys, "argv", [str(SCRIPT), *argv]):
                with self.assertRaises(SystemExit) as raised:
                    module.main()
            self.assertEqual(raised.exception.code, 2)
            self.assertEqual(calls, [])

    def test_blank_post_text_is_usage_error_before_credentials(self):
        r = self.run_cli("post", "--agent", "reviewer", "   ")
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertIn("give the message text", r.stderr)
        self.assertEqual(self.fleet_calls(), "")

    def test_wellformed_ack_reaches_credential_resolution(self):
        r = self.run_cli("ack", "--agent", "reviewer", "--up-to", "42")
        # The fake fleet fails, so token resolution must fail with exit 3 —
        # proving the well-formed verb was NOT stopped by usage validation.
        self.assertEqual(r.returncode, 3, r.stderr)
        self.assertIn("secrets", self.fleet_calls())


if __name__ == "__main__":
    unittest.main()
