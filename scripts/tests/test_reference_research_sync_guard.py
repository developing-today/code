"""Tests for reference_research_sync_guard (code#22125)."""

import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from reference_research_sync_guard import evaluate  # noqa: E402

GOOD = {
    "changed_surfaces": ["protocol"],
    "reference_chapter_updated_same_change": True,
    "affected_chapters_named": ["x"],
    "pages_build_verified": True,
    "deployed_artifact_checked": True,
    "deep_research_link": {
        "url": "https://e.test/r.html#a",
        "status": 200,
        "anchor_present": True,
    },
    "inventory_entry_updated": True,
}
MUTATIONS = [
    ("reference_chapter_updated_same_change", False),
    ("affected_chapters_named", []),
    ("pages_build_verified", False),
    ("deployed_artifact_checked", False),
    ("deep_research_link", {}),
    ("inventory_entry_updated", False),
    ("single_witness_claimed_as_policy", True),
]


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(evaluate(copy.deepcopy(GOOD)), [])


def _make(key, value):
    def test(self):
        record = copy.deepcopy(GOOD)
        record[key] = value
        self.assertNotEqual(evaluate(record), [])

    return test


for _i, (_k, _v) in enumerate(MUTATIONS):
    setattr(TestGuard, f"test_mutation_{_i}_{_k}", _make(_k, _v))

if __name__ == "__main__":
    unittest.main()
