import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

import k8s_job_disruption_policy as policy


def job(rules=None):
    manifest = {
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": {"name": "nightly"},
        "spec": {},
    }
    if rules is not None:
        manifest["spec"]["podFailurePolicy"] = {"rules": rules}
    return manifest


class JobTest(unittest.TestCase):
    def test_recommended_rule_passes(self):
        self.assertEqual(
            policy.validate_job(job([policy.recommended_rule()])), []
        )

    def test_missing_policy_flagged(self):
        self.assertTrue(policy.validate_job(job()))
        self.assertTrue(policy.validate_job(job([])))

    def test_count_action_for_disruption_flagged(self):
        rule = {
            "action": "Count",
            "onPodConditions": [{"type": "DisruptionTarget"}],
        }
        findings = policy.validate_job(job([rule]))
        self.assertTrue(any("Ignore" in f for f in findings))

    def test_no_disruption_rule_flagged(self):
        rule = {"action": "FailJob", "onExitCodes": {"operator": "In", "values": [42]}}
        findings = policy.validate_job(job([rule]))
        self.assertTrue(any("DisruptionTarget" in f for f in findings))

    def test_invalid_action_and_kind_flagged(self):
        rule = {"action": "Retry", "onPodConditions": [{"type": "DisruptionTarget"}]}
        self.assertTrue(policy.validate_job(job([rule])))
        self.assertTrue(policy.validate_job({"kind": "CronJob"}))


class AlertingTest(unittest.TestCase):
    def good(self):
        return {
            "reasons": sorted(policy.DISRUPTION_REASONS),
            "page_on_disruption": False,
            "counts_toward_retry_budget": False,
            "metric": "job_pod_disruptions_total",
        }

    def test_good_alerting_passes(self):
        self.assertEqual(policy.validate_alerting(self.good()), [])

    def test_missing_reason_flagged(self):
        config = self.good()
        config["reasons"] = config["reasons"][:-1]
        findings = policy.validate_alerting(config)
        self.assertTrue(any("misses" in f for f in findings))

    def test_paging_and_retry_budget_flagged(self):
        config = self.good()
        config["page_on_disruption"] = True
        config["counts_toward_retry_budget"] = True
        config["metric"] = ""
        self.assertEqual(len(policy.validate_alerting(config)), 3)


if __name__ == "__main__":
    unittest.main()
