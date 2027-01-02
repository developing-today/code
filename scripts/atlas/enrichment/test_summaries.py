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
"""

import unittest

import enrich
import summaries


class SensitivityOracle(unittest.TestCase):
    def test_only_shareable_personal_eligible(self):
        for good in ("shareable", "personal", "public", "internal"):
            self.assertTrue(enrich.eligible(good), good)
        for bad in ("local-only", "secret-bearing", "private",
                    "sensitive", "excluded_personal_life", None, ""):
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
            "Summary:  The record fixed the parser\nand added tests.")
        self.assertEqual(
            out, "The record fixed the parser and added tests.")


class CapOracle(unittest.TestCase):
    def test_reservation_positive_monotone_bounded(self):
        small = summaries.est_neurons("x" * 400)
        full = summaries.est_neurons("x" * summaries.MAX_INPUT_CHARS)
        self.assertGreater(small, 0)
        self.assertGreater(full, small)
        # A full-size chunk must reserve well under 1% of the
        # 10,000-neuron daily free allocation.
        self.assertLess(full, 100)


if __name__ == "__main__":
    unittest.main()
