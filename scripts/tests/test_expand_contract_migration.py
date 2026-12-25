import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from expand_contract_migration import (
    advance,
    initial_state,
    next_batch_size,
    rollback_plan,
    validate_plan,
    verify_resume,
)

PLAN = {
    "from_schema": "v1",
    "to_schema": "v2",
    "source_generation": "gen-v1",
    "derived_generation": "gen-v2",
    "preserve_original": True,
    "batch_cap": 500,
    "iops_budget": 2000,
}


class T(unittest.TestCase):
    def test_valid_plan(self):
        self.assertEqual(validate_plan(PLAN), [])

    def test_same_schema_and_generation_refused(self):
        bad = dict(PLAN, to_schema="v1", derived_generation="gen-v1")
        self.assertEqual(len(validate_plan(bad)), 2)

    def test_original_must_be_preserved(self):
        self.assertTrue(validate_plan(dict(PLAN, preserve_original=False)))

    def test_batch_throttled_by_budget_and_cap(self):
        self.assertEqual(next_batch_size(PLAN, 10000, 1, 0), 500)
        self.assertEqual(next_batch_size(PLAN, 10000, 1, 1900), 100)
        self.assertEqual(next_batch_size(PLAN, 10000, 1, 2000), 0)
        self.assertEqual(next_batch_size(PLAN, 10, 1, 0), 10)

    def test_nonpositive_window_admits_nothing(self):
        self.assertEqual(next_batch_size(PLAN, 100, 0, 0), 0)

    def test_watermark_never_regresses(self):
        s = advance(PLAN, initial_state(PLAN), 100, 100)
        with self.assertRaises(ValueError):
            advance(PLAN, s, 99, 0)
        with self.assertRaises(ValueError):
            advance(PLAN, s, 100, 1)

    def test_resume_and_rollback(self):
        s = initial_state(PLAN)
        self.assertEqual(verify_resume(PLAN, s), [])
        forged = dict(s, digest="sha256:" + "0" * 64)
        self.assertTrue(verify_resume(PLAN, forged))
        rb = rollback_plan(PLAN)
        self.assertEqual(rb["drop_generation"], "gen-v2")
        self.assertFalse(rb["original_bytes_touched"])


if __name__ == "__main__":
    unittest.main()
