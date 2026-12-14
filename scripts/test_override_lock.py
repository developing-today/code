#!/usr/bin/env python3
"""Oracle: the same flock inode excludes apply and system activation both ways.

Pipe barriers, not timing sleeps, delimit the critical sections. No real Home
Manager/system activation runs. Fixture identity is injected; production is root.
Arguments: none (unittest owns its test-selection arguments).
"""

import contextlib
import fcntl
import functools
import importlib.util
import multiprocessing
import os
import pathlib
import subprocess
import tempfile
import unittest
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "apply_tests", HERE / "test_override_apply.py"
)
fixtures = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixtures)
ledger = fixtures.ledger


def system_holder(path, channel):
    # The root wrapper uses this same read-only FD + nonblocking flock protocol.
    with open(path, "rb") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        channel.send("locked")
        channel.recv()


def apply_holder(path, directory, channel):
    factory = functools.partial(
        ledger.activation_lock, pathlib.Path(path), owner=(os.getuid(), os.getgid())
    )

    def home_manager(*args, **kwargs):
        channel.send("applying")
        channel.recv()
        return subprocess.CompletedProcess(args, 0)

    with (
        mock.patch.object(ledger.shutil, "which", return_value="fixture-home-manager"),
        mock.patch.object(ledger.subprocess, "run", side_effect=home_manager),
    ):
        ledger.apply_with_home_manager(
            pathlib.Path(directory),
            fixtures.valid_record(),
            ["switch"],
            lock_factory=factory,
        )


class CooperativeLockTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = pathlib.Path(self.tmp.name)
        self.root.chmod(0o755)
        self.path = self.root / "activation.lock"
        self.path.touch(mode=0o660)
        self.path.chmod(0o660)
        self.factory = functools.partial(
            ledger.activation_lock, self.path, owner=(os.getuid(), os.getgid())
        )

    @contextlib.contextmanager
    def holder(self, target):
        parent, child = multiprocessing.Pipe()
        args = (
            (str(self.path), child)
            if target == system_holder
            else (str(self.path), str(self.root / "ledger"), child)
        )
        process = multiprocessing.get_context("spawn").Process(target=target, args=args)
        process.start()
        try:
            self.assertTrue(parent.poll(10), "holder never reached its barrier")
            self.assertIn(parent.recv(), ("locked", "applying"))
            yield
        finally:
            parent.send("release")
            process.join(10)
            if process.is_alive():
                process.terminate()
                process.join()
            self.assertEqual(process.exitcode, 0)
            parent.close()
            child.close()

    def test_system_lock_prevents_apply_before_record_or_command(self):
        with (
            self.holder(system_holder),
            mock.patch.object(ledger.subprocess, "run") as run,
        ):
            with self.assertRaisesRegex(ledger.LedgerError, "busy"):
                ledger.apply_with_home_manager(
                    self.root / "ledger",
                    fixtures.valid_record(),
                    ["switch"],
                    lock_factory=self.factory,
                )
            run.assert_not_called()
            self.assertFalse((self.root / "ledger").exists())

    def test_apply_holds_lock_through_home_manager_exit(self):
        with self.holder(apply_holder), open(self.path, "rb") as handle:
            with self.assertRaises(BlockingIOError):
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        with self.factory():
            pass

    def test_exception_releases_lock_and_retains_record(self):
        with (
            mock.patch.object(ledger.shutil, "which", return_value="fixture"),
            mock.patch.object(
                ledger.subprocess, "run", side_effect=OSError("fixture failure")
            ),
        ):
            with self.assertRaises(ledger.LedgerError):
                ledger.apply_with_home_manager(
                    self.root / "ledger",
                    fixtures.valid_record(),
                    ["switch"],
                    lock_factory=self.factory,
                )
        self.assertEqual(len(ledger.load_ledger(self.root / "ledger")), 1)
        with self.factory():
            pass

    def test_missing_malformed_and_unwritable_locks_fail_closed(self):
        for mode in (0o600, 0o666, 0o440):
            with self.subTest(mode=mode):
                self.path.chmod(mode)
                with self.assertRaises(ledger.LedgerError), self.factory():
                    self.fail("malformed lock accepted")
        self.path.unlink()
        with self.assertRaises(ledger.LedgerError), self.factory():
            self.fail("missing lock created")
        self.assertFalse(self.path.exists())
        self.path.symlink_to(self.root / "elsewhere")
        with self.assertRaises(ledger.LedgerError), self.factory():
            self.fail("symlink accepted")

    def test_fixed_production_wiring(self):
        self.assertEqual(
            str(ledger.DEFAULT_LOCK_PATH), "/run/fleet-overrides/activation.lock"
        )
        source = (HERE.parent / "nixos/hosts/amd-agent-rebuild.nix").read_text()
        self.assertIn(
            "f /run/fleet-overrides/activation.lock 0660 root users -", source
        )
        self.assertIn("d /run/fleet-overrides 0755 root root -", source)
        self.assertIn("exec 9</run/fleet-overrides/activation.lock", source)
        self.assertNotIn("9>/run/", source)


if __name__ == "__main__":
    unittest.main()
