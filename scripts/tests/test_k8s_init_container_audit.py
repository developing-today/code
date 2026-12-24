import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

import k8s_init_container_audit as audit


def pod(init, annotations=None, app_cpu="500m", app_mem="512Mi"):
    result = {
        "spec": {
            "containers": [
                {
                    "name": "app",
                    "image": "app:1.2.3",
                    "resources": {
                        "requests": {"cpu": app_cpu, "memory": app_mem}
                    },
                }
            ],
            "initContainers": [init],
        }
    }
    if annotations:
        result["metadata"] = {"annotations": annotations}
    return result


GOOD_INIT = {
    "name": "migrate",
    "image": "migrate:1.2.3",
    "command": ["sh", "-c", "mkdir -p /data && migrate up"],
    "resources": {"requests": {"cpu": "1", "memory": "1Gi"}},
}


class InitContainerAuditTest(unittest.TestCase):
    def test_attested_guarded_init_passes(self):
        p = pod(GOOD_INIT, {audit.ANNOTATION: "migrate=verified"})
        self.assertEqual(
            audit.audit_pod(p, budget={"cpu": "2", "memory": "4Gi"}),
            [],
        )

    def test_append_is_flagged_even_when_attested(self):
        init = dict(GOOD_INIT, command=["sh", "-c", "echo x >> /data/f"])
        p = pod(init, {audit.ANNOTATION: "migrate=verified"})
        findings = audit.audit_pod(p)
        self.assertTrue(any("appends" in f for f in findings))

    def test_unguarded_unattested_init_flagged(self):
        init = dict(GOOD_INIT, command=["migrate", "up"])
        findings = audit.audit_pod(pod(init))
        self.assertTrue(any("idempotency" in f for f in findings))

    def test_mkdir_without_p_and_ln_without_f_flagged(self):
        init = dict(
            GOOD_INIT,
            command=["sh", "-c", "mkdir /data; ln -s /a /b"],
        )
        findings = audit.audit_pod(
            pod(init, {audit.ANNOTATION: "migrate=verified"})
        )
        self.assertTrue(any("mkdir" in f for f in findings))
        self.assertTrue(any("ln -s" in f for f in findings))

    def test_missing_requests_flagged(self):
        init = {k: v for k, v in GOOD_INIT.items() if k != "resources"}
        findings = audit.audit_pod(
            pod(init, {audit.ANNOTATION: "migrate=verified"})
        )
        self.assertTrue(any("cpu request" in f for f in findings))
        self.assertTrue(any("memory request" in f for f in findings))

    def test_untagged_image_flagged(self):
        init = dict(GOOD_INIT, image="migrate:latest")
        findings = audit.audit_pod(
            pod(init, {audit.ANNOTATION: "migrate=verified"})
        )
        self.assertTrue(any("image" in f for f in findings))

    def test_effective_request_is_init_peak_not_app_sum(self):
        p = pod(GOOD_INIT, {audit.ANNOTATION: "migrate=verified"})
        effective = audit.effective_requests(p)
        self.assertEqual(effective["cpu"], 1000)
        self.assertEqual(effective["memory"], 1024 ** 3)

    def test_budget_exceeded_by_init_peak(self):
        p = pod(GOOD_INIT, {audit.ANNOTATION: "migrate=verified"})
        findings = audit.audit_pod(
            p, budget={"cpu": "750m", "memory": "4Gi"}
        )
        self.assertTrue(any("budget" in f for f in findings))
        self.assertEqual(audit.parse_cpu("250m"), 250)
        self.assertEqual(audit.parse_memory("512Mi"), 512 * 1024 ** 2)


if __name__ == "__main__":
    unittest.main()
