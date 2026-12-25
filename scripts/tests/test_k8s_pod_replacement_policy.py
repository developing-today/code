import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import k8s_pod_replacement_policy as k


def job(policy=None, gpu=False, kueue=False, **spec):
    container = {"name": "main", "resources": {}}
    if gpu:
        container["resources"] = {"limits": {"nvidia.com/gpu": 2}}
    manifest = {
        "kind": "Job",
        "metadata": {"name": "train"},
        "spec": {"template": {"spec": {"containers": [container]}}},
    }
    if policy:
        manifest["spec"]["podReplacementPolicy"] = policy
    if kueue:
        manifest["metadata"]["labels"] = {"kueue.x-k8s.io/queue-name": "batch"}
    manifest["spec"].update(spec)
    return manifest


class PodReplacementPolicyTest(unittest.TestCase):
    def test_gpu_job_without_policy_flagged(self):
        self.assertTrue(k.audit_job(job(gpu=True)))

    def test_gpu_job_with_failed_ok(self):
        self.assertEqual(k.audit_job(job(policy="Failed", gpu=True)), [])

    def test_gpu_job_terminating_or_failed_flagged(self):
        self.assertTrue(k.audit_job(job(policy="TerminatingOrFailed", gpu=True)))

    def test_kueue_job_flagged(self):
        findings = k.audit_job(job(kueue=True))
        self.assertTrue(any("Kueue" in f for f in findings))

    def test_plain_job_unset_ok(self):
        self.assertEqual(k.audit_job(job()), [])

    def test_declared_quota_sensitive(self):
        self.assertTrue(k.audit_job(job(), quota_sensitive=True))
        findings = k.audit_jobs([job()], quota_sensitive_names={"train"})
        self.assertTrue(findings[0].startswith("train: "))

    def test_invalid_policy(self):
        findings = k.audit_job(job(policy="Whenever"))
        self.assertTrue(any("invalid" in f for f in findings))

    def test_non_job_rejected(self):
        self.assertTrue(k.audit_job({"kind": "Deployment"}))


if __name__ == "__main__":
    unittest.main()
