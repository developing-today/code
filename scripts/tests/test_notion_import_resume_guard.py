import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import notion_import_resume_guard as guard


GOOD = {
    "interrupted": True,
    "resumed": True,
    "dedupe_on_resume": True,
    "checkpoint": {"cursor": "page-42", "source_identity": "ws-1"},
    "rate_limited": True,
    "backoff": True,
    "attachments": {"expected": 5, "fetched": 5},
    "failed_objects": 0,
    "reported": "complete",
    "creates_on_resume": 0,
    "new_source_objects": 0,
}


class GuardTest(unittest.TestCase):
    def test_good_clean(self):
        r = copy.deepcopy(GOOD)
        self.assertEqual(guard.validate(r), [])

    def test_no_cursor(self):
        r = copy.deepcopy(GOOD)
        r["checkpoint"] = {}
        self.assertTrue(guard.validate(r))

    def test_resume_no_dedupe(self):
        r = copy.deepcopy(GOOD)
        r["dedupe_on_resume"] = False
        self.assertTrue(guard.validate(r))

    def test_rate_limit_no_backoff(self):
        r = copy.deepcopy(GOOD)
        r["backoff"] = False
        self.assertTrue(guard.validate(r))

    def test_attachments_incomplete_complete(self):
        r = copy.deepcopy(GOOD)
        r["attachments"]["fetched"] = 3
        self.assertTrue(guard.validate(r))

    def test_failed_reported_complete(self):
        r = copy.deepcopy(GOOD)
        r["failed_objects"] = 2
        self.assertTrue(guard.validate(r))

    def test_failed_no_manifest(self):
        r = copy.deepcopy(GOOD)
        r["failed_objects"] = 2
        r["reported"] = "partial"
        self.assertTrue(guard.validate(r))

    def test_resume_creates_duplicates(self):
        r = copy.deepcopy(GOOD)
        r["creates_on_resume"] = 4
        self.assertTrue(guard.validate(r))


if __name__ == "__main__":
    unittest.main()
