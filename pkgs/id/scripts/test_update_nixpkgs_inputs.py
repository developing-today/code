"""Regression tests for the Hydra cache-gate payload boundary."""

import runpy
import unittest
from pathlib import Path

gate = runpy.run_path(str(Path(__file__).with_name("update-nixpkgs-inputs.py")))
parse_latest = gate["parse_latest_finished_eval_id"]
HydraGateError = gate["HydraGateError"]


def payload(eval_id, status=0):
    return {"buildstatus": status, "jobsetevals": [eval_id]}


class ParseLatestFinishedEvalIdTests(unittest.TestCase):
    def test_accepts_positive_int_and_ascii_digit_string(self):
        self.assertEqual(parse_latest(payload(123)), 123)
        self.assertEqual(parse_latest(payload("123")), 123)
        self.assertEqual(parse_latest({"jobsetevals": [7]}), 7)

    def test_refuses_non_positive_or_malformed_eval_ids(self):
        for eval_id in (-5, 0, "0", "-5", " 12", "12\n", 12.0, True, None, [12]):
            with self.subTest(eval_id=eval_id):
                with self.assertRaises(HydraGateError):
                    parse_latest(payload(eval_id))

    def test_refuses_unicode_digit_eval_ids(self):
        # "²".isdigit() is true but int() rejects it raw; Arabic-Indic
        # digits would silently parse. Both must fail closed.
        for eval_id in ("²", "١٢٣"):
            with self.subTest(eval_id=eval_id):
                with self.assertRaisesRegex(HydraGateError, "unexpected jobsetevals"):
                    parse_latest(payload(eval_id))

    def test_refuses_non_int_or_failed_buildstatus(self):
        for status in (False, 0.0, "0", 1, -1):
            with self.subTest(status=status):
                with self.assertRaisesRegex(HydraGateError, "did not succeed"):
                    parse_latest(payload(123, status=status))


if __name__ == "__main__":
    unittest.main()
