import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from k8s_indexed_job_check import (  # noqa: E402
    GOOD_JOB, failjob_exit_codes, simulate, validate_job)


class TestValidate(unittest.TestCase):
    def test_good_job(self):
        self.assertEqual(validate_job(GOOD_JOB), [])
        self.assertEqual(failjob_exit_codes(GOOD_JOB), {42, 43})

    def test_non_indexed_and_restart_policy(self):
        job = copy.deepcopy(GOOD_JOB)
        job["spec"]["completionMode"] = "NonIndexed"
        job["spec"]["template"]["spec"]["restartPolicy"] = "OnFailure"
        findings = validate_job(job)
        self.assertEqual(len(findings), 2, findings)

    def test_missing_failure_policy_rules(self):
        job = copy.deepcopy(GOOD_JOB)
        job["spec"]["podFailurePolicy"] = {"rules": []}
        findings = validate_job(job)
        self.assertTrue(any("DisruptionTarget" in f for f in findings))
        self.assertTrue(any("FailJob" in f for f in findings))

    def test_missing_budgets(self):
        job = copy.deepcopy(GOOD_JOB)
        del job["spec"]["backoffLimitPerIndex"]
        del job["spec"]["maxFailedIndexes"]
        findings = validate_job(job)
        self.assertEqual(len(findings), 2, findings)

    def test_budget_sanity(self):
        job = copy.deepcopy(GOOD_JOB)
        job["spec"]["maxFailedIndexes"] = 8
        job["spec"]["backoffLimitPerIndex"] = 99
        findings = validate_job(job)
        self.assertTrue(any("maxFailedIndexes" in f for f in findings))
        self.assertTrue(any("backoffLimitPerIndex exceeds" in f
                            for f in findings))


class TestSimulate(unittest.TestCase):
    def test_all_succeed(self):
        outcomes = {i: [0] for i in range(8)}
        self.assertEqual(simulate(GOOD_JOB, outcomes)["result"],
                         "succeeded")

    def test_non_retriable_fails_fast(self):
        outcomes = {i: [0] for i in range(8)}
        outcomes[5] = [1, 43]
        result = simulate(GOOD_JOB, outcomes)
        self.assertEqual(result["result"], "failed-fast")
        self.assertEqual(result["index"], 5)

    def test_disruption_does_not_consume_retries(self):
        outcomes = {i: [0] for i in range(8)}
        outcomes[0] = ["disrupted"] * 5 + [0]
        self.assertEqual(simulate(GOOD_JOB, outcomes)["result"],
                         "succeeded")

    def test_per_index_budget_and_max_failed(self):
        outcomes = {i: [0] for i in range(8)}
        outcomes[1] = [1, 1, 1]  # exceeds backoffLimitPerIndex=2
        outcomes[2] = [1, 1, 1]
        result = simulate(GOOD_JOB, outcomes)
        self.assertEqual(result["result"], "budget-exhausted")

    def test_incomplete_outcomes(self):
        self.assertEqual(simulate(GOOD_JOB, {0: [0]})["result"],
                         "incomplete")


if __name__ == "__main__":
    unittest.main()
