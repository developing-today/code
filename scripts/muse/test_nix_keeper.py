#!/usr/bin/env python3
"""Oracles: additive ACL model, fail-closed malformed inputs, store watermark model.
Run: python3 -I scripts/muse/test_nix_keeper.py (no live seat paths touched).
"""

import importlib.util
import pathlib
import random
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
        """Oracle: existing tuples preserved, one new gid, union mask, idempotence."""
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
            result = k.add_group(k.encode(entries), 0o700, 993, wanted)
            decoded = k.decode(result)
            for entry in entries:
                if entry[0] != 16:
                    self.assertIn(entry, decoded)
            self.assertIn((16, mask | group | extra | wanted, k.UNDEFINED), decoded)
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
