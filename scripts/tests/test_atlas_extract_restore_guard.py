import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from atlas_extract_restore_guard import check  # noqa: E402

OK = {
    "corpora": [
        {
            "name": "notes",
            "backup": True,
            "plain_extract": True,
            "extract": "cas:abc",
            "extract_hash_verified": True,
            "restore_drill_at": "2026-12-24",
            "occurrences_before": 10,
            "occurrences_after_restore": 10,
        }
    ],
    "vector_resolution": {
        "multi_db": True,
        "tie_break_named": True,
        "deterministic": True,
    },
}


class TestGuard(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(check(copy.deepcopy(OK)), [])

    def test_no_backup(self):
        r = copy.deepcopy(OK)
        r["corpora"][0]["backup"] = False
        self.assertTrue(any("no backup" in f for f in check(r)))

    def test_no_extract(self):
        r = copy.deepcopy(OK)
        r["corpora"][0]["plain_extract"] = False
        self.assertTrue(any("plain extract" in f for f in check(r)))

    def test_hash_unverified(self):
        r = copy.deepcopy(OK)
        r["corpora"][0]["extract_hash_verified"] = False
        self.assertTrue(any("hash" in f for f in check(r)))

    def test_no_drill(self):
        r = copy.deepcopy(OK)
        r["corpora"][0]["restore_drill_at"] = None
        self.assertTrue(any("restore drill" in f for f in check(r)))

    def test_stripped(self):
        r = copy.deepcopy(OK)
        r["corpora"][0]["stripped_for_space"] = True
        self.assertTrue(any("stripped" in f for f in check(r)))

    def test_lost_occurrences(self):
        r = copy.deepcopy(OK)
        r["corpora"][0]["occurrences_after_restore"] = 9
        self.assertTrue(any("lost occurrences" in f for f in check(r)))

    def test_no_tie_break(self):
        r = copy.deepcopy(OK)
        r["vector_resolution"]["tie_break_named"] = False
        self.assertTrue(any("tie-break" in f for f in check(r)))

    def test_nondeterministic(self):
        r = copy.deepcopy(OK)
        r["vector_resolution"]["deterministic"] = False
        self.assertTrue(any("not deterministic" in f for f in check(r)))


if __name__ == "__main__":
    unittest.main()
