"""Tests for ruleset_protection_evidence_guard (code#12313)."""

import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ruleset_protection_evidence_guard import evaluate  # noqa: E402

GOOD = {
    "repository": "developing-today/forum",
    "rulesets_readable": True,
    "pre_state_recorded": True,
    "bypass_actors_preserved": True,
    "classic_protection_preserved": True,
    "changes_applied": True,
    "post_state_reread": True,
    "rulesets": [
        {
            "rules": ["non_fast_forward"],
            "enforcement": "active",
            "target": "~DEFAULT_BRANCH",
        },
        {"rules": ["deletion"], "enforcement": "active", "target": "~DEFAULT_BRANCH"},
    ],
}
MUTATIONS = [
    ("repository", None),
    ("pre_state_recorded", False),
    ("bypass_actors_preserved", False),
    ("classic_protection_preserved", False),
    ("post_state_reread", False),
    ("rulesets", []),
    ("visibility_changed", True),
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
