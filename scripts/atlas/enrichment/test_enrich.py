"""Oracles for enrich.py (#37138).

- sensitivity oracle: only shareable/personal ever lease hosted.
- idempotency oracle: job_id is a pure function of content+task+schema.
- cap oracle: neuron estimate grows with text and stays positive.
"""

import unittest

import enrich


class SensitivityOracle(unittest.TestCase):
    def test_only_shareable_personal_eligible(self):
        self.assertTrue(enrich.eligible("shareable"))
        self.assertTrue(enrich.eligible("personal"))
        for bad in ("local-only", "secret-bearing", "excluded_personal_life",
                    None, "", "public", "internal"):
            self.assertFalse(enrich.eligible(bad), bad)


class IdempotencyOracle(unittest.TestCase):
    def test_job_id_stable_and_content_keyed(self):
        self.assertEqual(enrich.job_id("abc"), enrich.job_id("abc"))
        self.assertNotEqual(enrich.job_id("abc"), enrich.job_id("abd"))


class CapOracle(unittest.TestCase):
    def test_estimates_positive_and_monotone(self):
        small = enrich.est_neurons(enrich.est_tokens("x" * 100))
        big = enrich.est_neurons(enrich.est_tokens("x" * 100_000))
        self.assertGreater(small, 0)
        self.assertGreater(big, small)


if __name__ == "__main__":
    unittest.main()
