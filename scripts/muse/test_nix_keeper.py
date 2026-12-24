#!/usr/bin/env python3
"""Oracles: additive ACL model, fail-closed malformed inputs, store watermark model.
Run: python3 -I scripts/muse/test_nix_keeper.py (no live seat paths touched).
"""

import importlib.util
import pathlib
import os
from types import SimpleNamespace
import random
import shutil
import sqlite3
import struct
import tempfile
import unittest
from unittest.mock import patch

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("keeper", HERE / "nix-keeper-check.py")
k = importlib.util.module_from_spec(spec)
spec.loader.exec_module(k)


class KeeperTests(unittest.TestCase):
    def test_additive_model(self):
        """Oracle: preserve tuples AND effective rights, otherwise refuse; idempotent."""
        rng = random.Random(12752)
        for _ in range(500):
            group, mask, extra, wanted = [rng.randrange(8) for _ in range(4)]
            entries = [
                (1, 7, k.UNDEFINED),
                (4, group, k.UNDEFINED),
                (8, extra, 500),
                (16, mask, k.UNDEFINED),
                (32, 0, k.UNDEFINED),
            ]
            blob = k.encode(entries)
            if (group | extra) & wanted & ~mask:
                with self.assertRaises(ValueError):
                    k.add_group(blob, 0o700, 993, wanted)
                continue
            result = k.add_group(blob, 0o700, 993, wanted)
            decoded = k.decode(result)
            for entry in entries:
                if entry[0] != 16:
                    self.assertIn(entry, decoded)
            self.assertIn((16, mask | wanted, k.UNDEFINED), decoded)
            for value in (group, extra):
                self.assertEqual(value & mask, value & (mask | wanted))
            self.assertEqual(decoded.count((8, wanted, 993)), 1)
            self.assertEqual(k.add_group(result, 0o700, 993, wanted), result)

    def test_missing_acl_and_refusal(self):
        """Oracle: mode base synthesized; ambiguous ACLs never rewritten."""
        result = k.add_group(None, 0o750, 993, 1)
        self.assertIn((4, 5, k.UNDEFINED), k.decode(result))
        for blob in [
            b"",
            b"bad",
            struct.pack("<I", 99),
            k.encode(
                [
                    (1, 7, k.UNDEFINED),
                    (8, 1, 500),
                    (4, 0, k.UNDEFINED),
                    (32, 0, k.UNDEFINED),
                ]
            ),
            k.encode(
                [
                    (1, 7, k.UNDEFINED),
                    (4, 0, k.UNDEFINED),
                    (8, 4, 993),
                    (16, 4, k.UNDEFINED),
                    (32, 0, k.UNDEFINED),
                ]
            ),
        ]:
            with self.assertRaises(ValueError):
                k.add_group(blob, 0o700, 993, 1)

    def test_acl_double_confirmation_and_verification(self):
        """Oracle: write iff ACL absent AND functional denial; verify twice."""
        with tempfile.TemporaryDirectory() as root:
            path = pathlib.Path(root)
            with (
                patch.object(k, "read_acl", return_value=None),
                patch.object(k, "probe", return_value=True),
                patch.object(k.os, "setxattr") as write,
            ):
                self.assertIsNone(k.check_acl(path, 993, 1, object()))
                write.assert_not_called()
            repaired = k.add_group(None, 0o700, 993, 1)
            with (
                patch.object(k, "read_acl", side_effect=[None, repaired]),
                patch.object(k, "probe", side_effect=[False, True]),
                patch.object(k.os, "setxattr") as write,
            ):
                self.assertIn("repaired", k.check_acl(path, 993, 1, object()))
                write.assert_called_once()
            with (
                patch.object(k, "read_acl", return_value=None),
                patch.object(k, "probe", return_value=False),
                patch.object(k.os, "setxattr", side_effect=PermissionError),
            ):
                with self.assertRaises(PermissionError):
                    k.check_acl(path, 993, 1, object())

    def test_store_detection_only(self):
        """Oracle: count threshold, monotonic watermark, byte-identical DB."""
        with tempfile.TemporaryDirectory() as root:
            db, watermark = pathlib.Path(root) / "db", pathlib.Path(root) / "watermark"
            with sqlite3.connect(db) as conn:
                conn.execute("create table ValidPaths (id integer)")
                conn.executemany(
                    "insert into ValidPaths values (?)", [(i,) for i in range(100)]
                )
            before = db.read_bytes()
            self.assertIsNone(k.check_store(db, watermark))
            self.assertEqual(watermark.read_text().strip(), "100")
            watermark.write_text("1000\n")
            self.assertIn("collapse-FAILED", k.check_store(db, watermark))
            self.assertEqual(watermark.read_text(), "1000\n")
            self.assertEqual(db.read_bytes(), before)
            for bad in (
                "+100\n",
                "1_000\n",
                "-5\n",
                "\n",
                "10.5\n",
                "0100\n",
                "00\n",
                "9" * 13 + "\n",
                "9" * 5000 + "\n",
                # Padding a valid count past the keeper's own write
                # size is corruption, not a count to strip and trust.
                "100" + " " * 10000 + "\n",
            ):
                watermark.write_text(bad)
                with self.assertRaises(ValueError):
                    k.check_store(db, watermark)

    def test_watermark_temp_symlink_is_not_followed(self):
        """Oracle: a pre-planted temp symlink's target is never overwritten."""
        with tempfile.TemporaryDirectory() as root:
            db = pathlib.Path(root) / "db"
            watermark = pathlib.Path(root) / "nix-validpaths.max"
            victim = pathlib.Path(root) / "victim"
            victim.write_text("keep me\n")
            watermark.with_suffix(".tmp").symlink_to(victim)
            with sqlite3.connect(db) as conn:
                conn.execute("create table ValidPaths (id integer)")
                conn.executemany(
                    "insert into ValidPaths values (?)", [(i,) for i in range(10)]
                )
            self.assertIsNone(k.check_store(db, watermark))
            self.assertEqual(victim.read_text(), "keep me\n")
            self.assertEqual(watermark.read_text().strip(), "10")
            self.assertFalse(watermark.is_symlink())

    def test_watermark_temp_directory_does_not_block(self):
        """Oracle: a directory at the old predictable temp name is inert."""
        with tempfile.TemporaryDirectory() as root:
            db = pathlib.Path(root) / "db"
            watermark = pathlib.Path(root) / "nix-validpaths.max"
            watermark.with_suffix(".tmp").mkdir()
            with sqlite3.connect(db) as conn:
                conn.execute("create table ValidPaths (id integer)")
                conn.executemany(
                    "insert into ValidPaths values (?)", [(i,) for i in range(7)]
                )
            self.assertIsNone(k.check_store(db, watermark))
            self.assertEqual(watermark.read_text().strip(), "7")
            # No stray temp files are left beside the watermark.
            self.assertEqual(
                sorted(p.name for p in pathlib.Path(root).iterdir()),
                ["db", "nix-validpaths.max", "nix-validpaths.tmp"],
            )

    def test_nonregular_watermark_is_refused(self):
        """Oracle: FIFO/symlink/dir watermark is corruption, never read."""
        with tempfile.TemporaryDirectory() as root:
            db = pathlib.Path(root) / "db"
            watermark = pathlib.Path(root) / "nix-validpaths.max"
            with sqlite3.connect(db) as conn:
                conn.execute("create table ValidPaths (id integer)")
                conn.execute("insert into ValidPaths values (1)")
            os.mkfifo(watermark)
            with self.assertRaises(ValueError):
                k.check_store(db, watermark)
            watermark.unlink()
            victim = pathlib.Path(root) / "victim"
            victim.write_text("999\n")
            watermark.symlink_to(victim)
            with self.assertRaises(ValueError):
                k.check_store(db, watermark)
            self.assertEqual(victim.read_text(), "999\n")
            watermark.unlink()
            watermark.mkdir()
            with self.assertRaises(ValueError):
                k.check_store(db, watermark)

    def test_watermark_parent_symlink_is_refused(self):
        """Oracle: a symlinked state dir never redirects the write."""
        with tempfile.TemporaryDirectory() as root:
            db = pathlib.Path(root) / "db"
            with sqlite3.connect(db) as conn:
                conn.execute("create table ValidPaths (id integer)")
                conn.execute("insert into ValidPaths values (1)")
            victim = pathlib.Path(root) / "victim"
            victim.mkdir()
            (victim / "nix-validpaths.max").write_text("1\n")
            state = pathlib.Path(root) / "state"
            state.symlink_to(victim, target_is_directory=True)
            with self.assertRaises(ValueError):
                k.check_store(db, state / "nix-validpaths.max")
            self.assertEqual(
                (victim / "nix-validpaths.max").read_text(), "1\n"
            )
            self.assertEqual(
                [p.name for p in victim.iterdir()], ["nix-validpaths.max"]
            )

    def test_watermark_grandparent_symlink_is_refused(self):
        """Oracle: a symlinked state dir above fleet/ never redirects."""
        with tempfile.TemporaryDirectory() as root:
            db = pathlib.Path(root) / "db"
            with sqlite3.connect(db) as conn:
                conn.execute("create table ValidPaths (id integer)")
                conn.execute("insert into ValidPaths values (1)")
            victim = pathlib.Path(root) / "victim"
            (victim / "fleet").mkdir(parents=True)
            (victim / "fleet" / "nix-validpaths.max").write_text("1\n")
            state = pathlib.Path(root) / "state"
            state.symlink_to(victim, target_is_directory=True)
            with self.assertRaises(ValueError):
                k.check_store(db, state / "fleet" / "nix-validpaths.max")
            self.assertEqual(
                (victim / "fleet" / "nix-validpaths.max").read_text(), "1\n"
            )

    def test_watermark_write_is_fsynced(self):
        """Oracle: temp file and parent dir are fsynced around the rename."""
        with tempfile.TemporaryDirectory() as root:
            db = pathlib.Path(root) / "db"
            watermark = pathlib.Path(root) / "nix-validpaths.max"
            with sqlite3.connect(db) as conn:
                conn.execute("create table ValidPaths (id integer)")
                conn.execute("insert into ValidPaths values (1)")
            with patch.object(k.os, "fsync") as fsync:
                self.assertIsNone(k.check_store(db, watermark))
            self.assertGreaterEqual(fsync.call_count, 2)
            self.assertEqual(watermark.read_text().strip(), "1")

    @unittest.skipUnless(
        os.geteuid() == 0 and shutil.which("setpriv"),
        "real credential demotion requires root runner with setpriv",
    )
    def test_real_acl_repair_and_demoted_probe(self):
        """Oracle: kernel access denied before, allowed after, xattr idempotent."""
        user = SimpleNamespace(pw_uid=65534, pw_gid=65534)
        with tempfile.TemporaryDirectory(dir="/tmp") as root:
            parent = pathlib.Path(root)
            parent.chmod(0o755)
            target = parent / "restricted"
            target.mkdir(mode=0o700)
            self.assertFalse(k.probe(target, user, 1))
            self.assertIn("repaired", k.check_acl(target, 993, 1, user))
            before = k.read_acl(target)
            self.assertTrue(k.probe(target, user, 1))
            self.assertIsNone(k.check_acl(target, 993, 1, user))
            self.assertEqual(k.read_acl(target), before)
            file = target / "shim.so"
            file.write_text("fixture")
            file.chmod(0o600)
            self.assertIn("repaired", k.check_acl(file, 993, 4, user))
            self.assertTrue(k.probe(file, user, 4))

    def test_cli_rejects_before_live_work(self):
        """Oracle: argparse refuses typo/positional before boot assertions."""
        for arg in ("--typo", "unexpected"):
            with (
                patch.object(k.sys, "argv", ["checker", arg]),
                patch.object(k, "assert_boot") as boot,
            ):
                with self.assertRaises(SystemExit) as exit_code:
                    k.main()
                self.assertEqual(exit_code.exception.code, 2)
                boot.assert_not_called()

    def test_missing_database_is_not_created(self):
        """Oracle: read-only open fails without creating database or watermark."""
        with tempfile.TemporaryDirectory() as root:
            db, mark = pathlib.Path(root) / "missing", pathlib.Path(root) / "mark"
            with self.assertRaises(sqlite3.OperationalError):
                k.check_store(db, mark)
            self.assertFalse(db.exists())
            self.assertFalse(mark.exists())

    def test_noncanonical_acl_is_refused(self):
        """Oracle: ordering and duplicate defects are never normalized into writes."""
        entries = [(1, 7, k.UNDEFINED), (4, 0, k.UNDEFINED), (32, 0, k.UNDEFINED)]
        for bad in [list(reversed(entries)), entries + [entries[-1]]]:
            with self.assertRaises(ValueError):
                k.add_group(k.encode(bad), 0o700, 993, 1)

    def test_tracked_integration_before_warm_return(self):
        """Oracle: checker invocation precedes warm gate, installation guard exists."""
        text = (HERE / "init-ensure.sh").read_text()
        self.assertLess(
            text.index('python3 -I "$NIX_KEEPER"'), text.index("# --- Warm check:")
        )
        self.assertIn(
            "nix-keeper-check.py", (HERE / "check-seat-scripts.sh").read_text()
        )


if __name__ == "__main__":
    unittest.main()
