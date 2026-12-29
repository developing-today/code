import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_explorer_deploy_gate_guard import evaluate

OK = {
    "verifier": {"conclusion": "success", "verified_digest": "d1"},
    "artifact_digest": "d1",
    "rollback_target": "d0",
    "source_sha": "abc",
}


class T(unittest.TestCase):
    def test_clean_deploy(self):
        self.assertEqual(evaluate(dict(OK)), [])

    def test_red_verifier_named(self):
        d = dict(OK, verifier={"conclusion": "failure", "verified_digest": "d1"})
        self.assertIn("deploy-without-verifier-success", evaluate(d))

    def test_missing_digest_named(self):
        d = dict(OK)
        del d["artifact_digest"]
        self.assertIn("deploy-without-artifact-digest", evaluate(d))

    def test_digest_mismatch_named(self):
        d = dict(OK, artifact_digest="d2")
        self.assertIn("deployed-digest-not-verified-digest", evaluate(d))

    def test_missing_rollback_named(self):
        d = dict(OK)
        del d["rollback_target"]
        self.assertIn("deploy-without-rollback-target", evaluate(d))

    def test_rollback_is_artifact_named(self):
        d = dict(OK, rollback_target="d1")
        self.assertIn("rollback-target-is-deployed-artifact", evaluate(d))

    def test_missing_source_sha_named(self):
        d = dict(OK)
        del d["source_sha"]
        self.assertIn("deploy-without-source-sha", evaluate(d))

    def test_verifier_skipped_named(self):
        d = dict(OK, verifier_skipped=True)
        self.assertIn("verifier-skipped-for-deploy", evaluate(d))


if __name__ == "__main__":
    unittest.main()
