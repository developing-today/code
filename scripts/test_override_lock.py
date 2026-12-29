#!/usr/bin/env python3
"""Oracle: the same flock inode excludes apply and system activation both ways.

Pipe barriers, not timing sleeps, delimit the critical sections. No real Home
Manager/system activation runs. Fixture identity is injected; production is root.
Arguments: none (unittest owns its test-selection arguments).
"""

import contextlib
import fcntl
import functools
import grp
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


def shell_lock_command(path, suffix):
    helper = HERE.parent / "nixos/hosts/agent-rebuild-override-lock.sh"
    group = grp.getgrgid(os.getgid()).gr_name
    return [
        "bash",
        "-c",
        'source "$1"; agent_rebuild_lock_overrides "$2" "$3" "$4" "$4" || exit 1; '
        + suffix,
        "fixture",
        str(helper),
        str(path),
        str(os.getuid()),
        group,
    ]


def system_holder(path, channel):
    # Execute the same trusted shell helper embedded in the production wrapper.
    with subprocess.Popen(
        shell_lock_command(path, "echo locked; read -r release"),
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as process:
        if process.stdout.readline().strip() != "locked":
            raise RuntimeError("system helper did not lock")
        channel.send("locked")
        channel.recv()
        process.communicate("release\n")
        if process.returncode:
            raise RuntimeError("system helper failed")


def apply_holder(path, directory, channel):
    factory = functools.partial(
        ledger.activation_lock, pathlib.Path(path), owner=(os.getuid(), os.getgid())
    )

    def home_manager(*args, **kwargs):
        # Production explicitly passes the lock descriptor to foreground HM.
        inherited = kwargs["pass_fds"]
        if len(inherited) != 1 or os.fstat(inherited[0]).st_ino != os.stat(path).st_ino:
            raise RuntimeError("Home Manager did not inherit the shared lock inode")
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
            self.assertNotEqual(
                subprocess.run(
                    shell_lock_command(self.path, ":"), check=False
                ).returncode,
                0,
            )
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

    def test_special_files_and_replaceable_parent_denied_by_both_clients(self):
        self.path.unlink()
        os.mkfifo(self.path, 0o660)
        self.path.chmod(0o660)
        with self.assertRaises(ledger.LedgerError), self.factory():
            self.fail("FIFO accepted")
        self.assertNotEqual(
            subprocess.run(shell_lock_command(self.path, ":"), check=False).returncode,
            0,
        )
        self.path.unlink()
        self.path.touch(mode=0o660)
        self.path.chmod(0o660)
        os.link(self.path, self.root / "alias")
        with self.assertRaises(ledger.LedgerError), self.factory():
            self.fail("multiple links accepted")
        self.assertNotEqual(
            subprocess.run(shell_lock_command(self.path, ":"), check=False).returncode,
            0,
        )
        (self.root / "alias").unlink()
        self.root.chmod(0o777)
        with self.assertRaises(ledger.LedgerError), self.factory():
            self.fail("replaceable parent accepted")
        self.assertNotEqual(
            subprocess.run(shell_lock_command(self.path, ":"), check=False).returncode,
            0,
        )

    def test_strict_cli_parsing_precedes_lock_side_effects(self):
        with mock.patch.object(ledger, "activation_lock") as acquire:
            with self.assertRaises(SystemExit) as error:
                ledger.main(
                    [
                        "apply",
                        "--record",
                        "unused",
                        "--lock-path",
                        "wrong",
                        "--",
                        "switch",
                    ]
                )
            self.assertEqual(error.exception.code, 2)
            acquire.assert_not_called()

    def test_fixed_production_wiring(self):
        self.assertEqual(
            str(ledger.DEFAULT_LOCK_PATH), "/run/fleet-overrides/activation.lock"
        )
        source = (HERE.parent / "nixos/hosts/amd-agent-rebuild.nix").read_text()
        self.assertIn(
            "f /run/fleet-overrides/activation.lock 0660 root users -", source
        )
        self.assertIn("d /run/fleet-overrides 0755 root root -", source)
        self.assertIn("builtins.readFile ./agent-rebuild-override-lock.sh", source)
        helper = (
            HERE.parent / "nixos/hosts/agent-rebuild-override-lock.sh"
        ).read_text()
        self.assertIn("/run/fleet-overrides/activation.lock", helper)
        self.assertIn('exec 9<"$lock_path"', helper)
        self.assertNotIn("9>/run/", source)


if __name__ == "__main__":
    unittest.main()
