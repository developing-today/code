import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from openclaw_job_contract import (
    compare_runs,
    rollout_decision,
    validate_job_packet,
    validate_result_packet,
)


def packet(**overrides):
    base = {
        "job_id": "job-1",
        "job_class": "read_only_investigation",
        "scope": "inspect",
        "repo": "developing-today/code",
        "evidence_links": ["https://example.invalid/evidence"],
        "definition_of_done": ["root cause named"],
    }
    base.update(overrides)
    return base


def result(**overrides):
    base = {
        "job_id": "job-1",
        "job_class": "read_only_investigation",
        "outcome": "accepted",
        "artifacts": ["comment-1"],
        "tokens_used": 100,
        "wall_time_seconds": 10,
    }
    base.update(overrides)
    return base


class OpenClawJobContractTest(unittest.TestCase):
    def test_valid_packet(self):
        self.assertEqual(validate_job_packet(packet()), [])

    def test_implementation_requires_worktree(self):
        findings = validate_job_packet(packet(job_class="small_implementation"))
        self.assertTrue(any("worktree" in item for item in findings))

    def test_packet_requires_evidence_and_done_definition(self):
        findings = validate_job_packet(packet(evidence_links=[], definition_of_done=[]))
        self.assertEqual(len(findings), 2)

    def test_result_requires_complete_fields(self):
        findings = validate_result_packet(result(artifacts=[], tokens_used=-1))
        self.assertEqual(len(findings), 2)

    def test_failed_result_may_have_no_artifact_but_fields_present(self):
        self.assertEqual(
            validate_result_packet(result(outcome="failed", artifacts=[])), []
        )

    def test_rollout_order_and_volume_gate(self):
        self.assertFalse(
            rollout_decision("small_implementation", {"read_only_investigation"})[
                "allowed"
            ]
        )
        self.assertFalse(
            rollout_decision(
                "design_review",
                {"read_only_investigation"},
                grow_volume=True,
                review_accepted_rate=0.5,
            )["allowed"]
        )
        self.assertTrue(
            rollout_decision(
                "design_review",
                {"read_only_investigation"},
                grow_volume=True,
                review_accepted_rate=0.9,
            )["allowed"]
        )

    def test_comparison_requires_five_complete_and_baseline(self):
        incomplete = result(tokens_used=None)
        report = compare_runs([result()] * 4 + [incomplete], [result()])
        self.assertFalse(report["recommendation_ready"])
        self.assertEqual(report["incomplete_openclaw_jobs"], 1)
        report = compare_runs(
            [result()] * 5, [result(tokens_used=200, wall_time_seconds=20)]
        )
        self.assertTrue(report["recommendation_ready"])
        self.assertTrue(
            report["classes"]["read_only_investigation"]["recommend_openclaw_default"]
        )


if __name__ == "__main__":
    unittest.main()
