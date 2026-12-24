import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from saml_door_rollover_policy import (SamlError, assertion,
                                       metadata_set, rollover_step)

KEYS = [{"id": "k1", "state": "active", "cert": "c1"},
        {"id": "k2", "state": "published", "cert": "c2"}]

class T(unittest.TestCase):
    def test_nameid_is_account_for_every_door(self):
        for door in ("local", "github", "google", "microsoft"):
            self.assertEqual(assertion("acct-1", door)["name_id"],
                             "acct-1")
    def test_authn_context_reflects_door_class(self):
        self.assertEqual(assertion("a", "local")["authn_context"],
                         "password")
        self.assertEqual(assertion("a", "google")["authn_context"],
                         "federated")
        self.assertEqual(assertion("a", "google")["audit"]["door"],
                         "google")
    def test_unknown_door_refused(self):
        with self.assertRaises(SamlError):
            assertion("a", "carrier-pigeon")
    def test_metadata_overlap_serves_both(self):
        out = metadata_set(KEYS)
        self.assertEqual(out["active"], "k1")
        self.assertEqual(out["served"], ["k1", "k2"])
    def test_exactly_one_active(self):
        with self.assertRaises(SamlError):
            metadata_set([{"id": "k1", "state": "published",
                           "cert": "c"}])
        with self.assertRaises(SamlError):
            metadata_set(KEYS + [{"id": "k3", "state": "active",
                                  "cert": "c3"}])
    def test_flip_requires_overlap(self):
        with self.assertRaises(SamlError):
            rollover_step("flip-active",
                          [{"id": "k1", "state": "active",
                            "cert": "c1"}])
        self.assertTrue(rollover_step("flip-active", KEYS)["allowed"])
    def test_retire_requires_sp_ack(self):
        with self.assertRaises(SamlError):
            rollover_step("retire-old", KEYS)
        self.assertTrue(rollover_step(
            "retire-old", KEYS, sp_acknowledged=True)["allowed"])

if __name__ == "__main__":
    unittest.main()
