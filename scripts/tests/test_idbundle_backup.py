import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import unittest
from idbundle_backup import *


class T(unittest.TestCase):
    def test_plan(self):
        self.assertEqual(chunk_plan(0), [(0, 0)])
        self.assertEqual(len(chunk_plan(CHUNK * 2 + 1)), 3)

    def test_chain_bound(self):
        with self.assertRaises(ValueError):
            digest_chain([b"x" * (CHUNK + 1)])

    def test_admit(self):
        c = [b"a" * 10]
        m = build_manifest("w.redb", c, 2)
        self.assertTrue(admit_restore(m, c, 1)["admit"])

    def test_tamper_refused(self):
        c = [b"a" * 10]
        m = build_manifest("w.redb", c, 2)
        self.assertIn("digest-chain", admit_restore(m, [b"b" * 10], 1)["refusals"])

    def test_generation(self):
        c = [b"a"]
        m = build_manifest("w", c, 2)
        self.assertIn("generation-not-newer", admit_restore(m, c, 2)["refusals"])

    def test_lock(self):
        self.assertEqual(stale_lock_decision(9999, True, 9999), "hold-live-owner")
        self.assertEqual(stale_lock_decision(9999, False, 9999), "reclaim")
        self.assertEqual(
            stale_lock_decision(10, False, 10), "wait-owner-maybe-restarting"
        )

    def test_compaction(self):
        self.assertTrue(compaction_due(100, 900, min_total=100))
        self.assertFalse(compaction_due(900, 100, min_total=100))


if __name__ == "__main__":
    unittest.main()
