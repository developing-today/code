import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_explorer_deploy_smoke_gate_guard import validate_deploy


def deploy(**kw):
    d = {
        "deployed_digest": "sha256:abc",
        "promoted": True,
        "traffic_shifted": True,
        "smoke": {
            "result": "pass",
            "digest": "sha256:abc",
            "duration_seconds": 42,
            "skipped": False,
        },
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_deploy(deploy()), [])

    def test_promoted_without_smoke(self):
        self.assertTrue(
            any("without a smoke" in x for x in validate_deploy(deploy(smoke=None)))
        )

    def test_promoted_skipped_smoke(self):
        d = deploy()
        d["smoke"]["skipped"] = True
        self.assertTrue(any("skipped" in x for x in validate_deploy(d)))

    def test_promoted_failed_smoke(self):
        d = deploy()
        d["smoke"].update(result="fail", incident="inc-1")
        self.assertTrue(any("smoke result" in x for x in validate_deploy(d)))

    def test_digest_mismatch(self):
        d = deploy()
        d["smoke"]["digest"] = "sha256:other"
        self.assertTrue(any("does not match" in x for x in validate_deploy(d)))

    def test_smoke_duration_bound(self):
        d = deploy()
        d["smoke"]["duration_seconds"] = 9999
        self.assertTrue(any("outside bound" in x for x in validate_deploy(d)))

    def test_failed_smoke_needs_incident(self):
        d = deploy(promoted=False, traffic_shifted=False)
        d["smoke"].update(result="fail")
        self.assertTrue(any("without named incident" in x for x in validate_deploy(d)))

    def test_traffic_before_promotion(self):
        d = deploy(promoted=False)
        self.assertTrue(any("before promotion" in x for x in validate_deploy(d)))


if __name__ == "__main__":
    unittest.main()
