"""Tests for hosted_world_public_server_guard (code#6286)."""

import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hosted_world_public_server_guard import evaluate  # noqa: E402

GOOD = {
    "previous_design_written": True,
    "previous_questions_dispositioned": True,
    "outline": {
        "sharding": True,
        "private_tunnels": True,
        "abuse_controls": True,
        "cost_model": True,
        "operator_tooling": True,
        "open_questions": ["q"],
        "dependencies_named": True,
    },
    "principles_checked": {
        "local_first": "ok",
        "hostable_any_scale": "ok",
        "p2p_equals_hosted": "ok",
        "hosted_backstop_not_requirement": "ok",
    },
    "next_step_breakdown": ["#1"],
}
MUTATIONS = [
    ("previous_design_written", False),
    ("previous_questions_dispositioned", False),
    ("outline", {}),
    ("principles_checked", {}),
    ("next_step_breakdown", []),
    ("hosted_required_for_p2p", True),
    ("previous_design_written", False),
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
