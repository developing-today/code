#!/usr/bin/env python3
"""Tests for oc-attach.py's forward start-up (code#20505).

Oracle: OpenSSH's `-f` contract. The parent exits 0 once the master is
authenticated and its forward is set up, leaving the master in the
background; a non-zero exit is a failed start. So a 0 exit while the
service is still coming up is not a dead tunnel, and after it the control
socket (`ssh -O check`) is the master's liveness.

Run: python3 -m unittest scripts.test_oc_attach
"""

import importlib.util
import os
import pathlib
import tempfile
import unittest
from unittest.mock import patch

HERE = pathlib.Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("oc_attach", HERE / "oc-attach.py")
oc = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(oc)

DISC = {"url": "http://127.0.0.1:13420", "password": "not-a-real-secret"}


class FakeParent:
    """The `ssh -f` parent: running for `exits_after` polls, then `code`."""

    def __init__(self, code, exits_after=0):
        self.code = code
        self.exits_after = exits_after
        self.polls = 0
        self.returncode = None

    def poll(self):
        self.polls += 1
        if self.polls > self.exits_after:
            self.returncode = self.code
        return self.returncode


class EnsureForwardTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        env = patch.dict(os.environ, {"HTTPS_PROXY": "http://proxy.invalid:1"})
        env.start()
        self.addCleanup(env.stop)
        sock = patch.object(oc, "CONTROL_SOCKET", pathlib.Path(self.tmp.name) / "cm")
        sock.start()
        self.addCleanup(sock.stop)
        sleep = patch("time.sleep")
        self.sleeps = sleep.start()
        self.addCleanup(sleep.stop)

    def run_forward(self, parent, health, alive):
        """Drive ensure_forward with scripted health and liveness answers."""
        health = iter(health)
        alive_calls = []

        def forward_alive():
            alive_calls.append(1)
            # The first call is ensure_forward's own "already up?" check.
            return False if len(alive_calls) == 1 else alive(len(alive_calls) - 1)

        with (
            patch.object(oc.subprocess, "Popen", return_value=parent) as popen,
            patch.object(oc, "forward_healthy", side_effect=lambda _d: next(health)),
            patch.object(oc, "forward_alive", side_effect=forward_alive),
        ):
            oc.ensure_forward(DISC)
        return popen, len(alive_calls) - 1

    def test_backgrounded_parent_keeps_waiting_for_health(self):
        # The parent exits 0 at once; the service answers on the third poll.
        parent = FakeParent(code=0)
        popen, checks = self.run_forward(
            parent, health=[False, False, False, True], alive=lambda _n: True
        )
        self.assertIn("-f", popen.call_args.args[0])
        self.assertEqual(checks, 2)

    def test_failed_start_still_fails_fast(self):
        parent = FakeParent(code=255)
        with self.assertRaises(SystemExit) as ctx:
            self.run_forward(parent, health=[False, False], alive=lambda _n: True)
        self.assertEqual(ctx.exception.code, 1)
        self.assertEqual(parent.polls, 1)

    def test_master_dying_after_backgrounding_is_reported(self):
        # Backgrounded fine, then the control socket stops answering.
        parent = FakeParent(code=0)
        with self.assertRaises(SystemExit):
            self.run_forward(
                parent, health=[False, False, False, False], alive=lambda n: n < 2
            )

    def test_parent_still_running_is_polled_until_it_settles(self):
        parent = FakeParent(code=0, exits_after=2)
        self.run_forward(
            parent, health=[False, False, False, False, True], alive=lambda _n: True
        )
        self.assertEqual(parent.polls, 3)


if __name__ == "__main__":
    unittest.main()
