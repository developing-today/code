"""Tests for satellite_writer_flip_guard (code#19822)."""

import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from satellite_writer_flip_guard import evaluate  # noqa: E402

GOOD = {
    "board": "s1",
    "actor": "operator",
    "runbook_followed": True,
    "evidence_posted": True,
    "parent_linked": True,
    "steps": [
        {"name": "verify_only", "mode": "verify", "lease_value": "laptop"},
        {"name": "flip"},
        {"name": "hosted_cycle", "lease_header_evidence": "h"},
        {"name": "rollback"},
        {"name": "laptop_cycle", "lease_header_evidence": "l"},
    ],
}
MUTATIONS = [
    ("board", None),
    ("actor", "lane"),
    ("runbook_followed", False),
    ("steps", []),
    ("evidence_posted", False),
    ("parent_linked", False),
    ("board", None),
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
