"""Oracles for summaries.py (#37138).

- sensitivity oracle: only shareable/personal (legacy) and
  public/internal (canonical) ever lease hosted
  (shared with enrich.py, re-asserted at this lane's boundary).
- input oracle: chunk text handed to the model is bounded.
- idempotency oracle: job_id is a pure function of content+task+schema.
- validation oracle: unusable model output is rejected, preamble
  is stripped, good summaries pass through normalized.
- cap oracle: neuron reservation grows with input and a full-size
  chunk reserves a small, positive slice of the free allocation.
- session oracle (cycle 3): BOTH session and label sensitivity
  stamps must be eligible; session input is bounded head+tail;
  the lease SQL gates on both stamps and anti-joins prior
  summaries; the per-run cap x 4 runs/day stays within the
  2,500-neuron/day summaries allocation.
"""

import unittest

import enrich
import summaries


class SensitivityOracle(unittest.TestCase):
    def test_only_shareable_personal_eligible(self):
        for good in ("shareable", "personal", "public", "internal"):
            self.assertTrue(enrich.eligible(good), good)
        for bad in (
            "local-only",
            "secret-bearing",
            "private",
            "sensitive",
            "excluded_personal_life",
            None,
            "",
        ):
            self.assertFalse(enrich.eligible(bad), bad)


class InputOracle(unittest.TestCase):
    def test_bounded(self):
        text = summaries.chunk_input("x" * 20000)
        self.assertEqual(len(text), summaries.MAX_INPUT_CHARS)

    def test_empty(self):
        self.assertEqual(summaries.chunk_input(None), "")
        self.assertEqual(summaries.chunk_input("  "), "")


class IdempotencyOracle(unittest.TestCase):
    def test_job_id_stable_and_content_keyed(self):
        self.assertEqual(summaries.job_id("abc"), summaries.job_id("abc"))
        self.assertNotEqual(summaries.job_id("abc"), summaries.job_id("abd"))


class ValidationOracle(unittest.TestCase):
    def test_rejects_short_and_long(self):
        self.assertIsNone(summaries.valid_summary("too short"))
        self.assertIsNone(summaries.valid_summary("x " * 500))
        self.assertIsNone(summaries.valid_summary(""))

    def test_strips_preamble_and_whitespace(self):
        out = summaries.valid_summary(
            "Summary:  The record fixed the parser\nand added tests."
        )
        self.assertEqual(out, "The record fixed the parser and added tests.")


class CapOracle(unittest.TestCase):
    def test_reservation_positive_monotone_bounded(self):
        small = summaries.est_neurons("x" * 400)
        full = summaries.est_neurons("x" * summaries.MAX_INPUT_CHARS)
        self.assertGreater(small, 0)
        self.assertGreater(full, small)
        # A full-size chunk must reserve well under 1% of the
        # 10,000-neuron daily free allocation.
        self.assertLess(full, 100)


class SessionOracle(unittest.TestCase):
    def test_both_stamps_must_be_eligible(self):
        self.assertTrue(
            summaries.session_eligible(
                {"sensitivity": "personal", "label_sensitivity": "personal"}
            )
        )
        self.assertTrue(
            summaries.session_eligible(
                {"sensitivity": "internal", "label_sensitivity": "public"}
            )
        )
        for row in (
            {"sensitivity": "local-only", "label_sensitivity": "personal"},
            {"sensitivity": "personal", "label_sensitivity": "local-only"},
            {"sensitivity": None, "label_sensitivity": "personal"},
            {"sensitivity": "personal", "label_sensitivity": None},
            {"sensitivity": "secret-bearing", "label_sensitivity": "sensitive"},
        ):
            self.assertFalse(summaries.session_eligible(row), row)

    def test_session_input_bounded_head_tail(self):
        msgs = [
            {"role": "user", "text": "HEAD " + "a" * 5000},
            {"role": "assistant", "text": "b" * 5000 + " TAIL"},
        ]
        text = summaries.session_input("A title", msgs)
        self.assertLessEqual(len(text), summaries.MAX_SESSION_INPUT_CHARS)
        self.assertIn("Title: A title", text)
        self.assertIn("HEAD", text)

    def test_session_input_empty(self):
        self.assertEqual(summaries.session_input(None, []), "")
        self.assertEqual(
            summaries.session_input("", [{"role": "user", "text": "  "}]), ""
        )

    def test_lease_sql_dual_gate_and_antijoin(self):
        sql = summaries.SESSION_LEASE_SQL
        self.assertIn("s.sensitivity IN", sql)
        self.assertIn("l.sensitivity IN", sql)
        self.assertIn("NOT EXISTS", sql)
        self.assertIn("atlas_session_summaries", sql)
        for bad in ("local-only", "secret-bearing", "private", "sensitive"):
            self.assertNotIn(bad, sql)

    def test_daily_cap_within_allocation(self):
        # 6-hourly loop: 4 runs/day, summaries allocation 2,500/day.
        self.assertLessEqual(summaries.MAX_NEURONS_PER_RUN_DEFAULT * 4, 2500)
        # A full-size session input reserves a bounded slice.
        full = summaries.est_neurons("x" * summaries.MAX_SESSION_INPUT_CHARS)
        self.assertLess(full, summaries.MAX_NEURONS_PER_RUN_DEFAULT / 10)


class ExitCodeOracle(unittest.TestCase):
    """Partial failure != failed run (cycle 4, run 53300451575:
    59/60 done + 1 unusable summary must not skip census/audit);
    leasing work and completing none of it still fails."""

    def test_partial_failure_exits_zero(self):
        self.assertEqual(
            summaries.exit_code({"leased": 60, "done": 59, "failed": 1}), 0
        )

    def test_total_failure_exits_one(self):
        self.assertEqual(
            summaries.exit_code({"leased": 60, "done": 0, "failed": 60}), 1
        )

    def test_dry_run_and_empty_lease_exit_zero(self):
        self.assertEqual(
            summaries.exit_code({"leased": 60, "done": 0, "dry_run": True}), 0
        )
        self.assertEqual(summaries.exit_code({"leased": 0, "done": 0, "failed": 0}), 0)


if __name__ == "__main__":
    unittest.main()
