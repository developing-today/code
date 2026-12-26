import hashlib
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hidden_commitment_binding_guard import check_commitments


def commit(value, nonce):
    return hashlib.sha256(f"{value}:{nonce}".encode()).hexdigest()


class CommitmentTests(unittest.TestCase):
    def test_valid_reveal_ok(self):
        rec = [
            {
                "player": "p1",
                "commitment": commit("rock", "n1"),
                "value": "rock",
                "nonce": "n1",
                "revealed": True,
            }
        ]
        self.assertEqual(check_commitments(rec, phase="reveal"), [])

    def test_early_reveal_named(self):
        rec = [{"player": "p1", "commitment": commit("rock", "n1"), "revealed": True}]
        self.assertIn("early-reveal:p1:phase-commit", check_commitments(rec))

    def test_opening_mismatch_named(self):
        rec = [
            {
                "player": "p1",
                "commitment": commit("rock", "n1"),
                "value": "paper",
                "nonce": "n1",
                "revealed": True,
            }
        ]
        self.assertIn("opening-mismatch:p1", check_commitments(rec, phase="reveal"))

    def test_nonce_reuse_named(self):
        rec = [
            {"player": "p1", "commitment": commit("rock", "n1"), "nonce": "n1"},
            {"player": "p2", "commitment": commit("paper", "n1"), "nonce": "n1"},
        ]
        self.assertIn("nonce-reuse:p1:p2", check_commitments(rec))

    def test_shared_commitment_named(self):
        c = commit("rock", "n1")
        rec = [{"player": "p1", "commitment": c}, {"player": "p2", "commitment": c}]
        self.assertIn("commitment-shared:p1:p2", check_commitments(rec))

    def test_weak_digest_named(self):
        rec = [{"player": "p1", "commitment": "a" * 40, "algorithm": "sha1"}]
        self.assertIn("weak-digest:p1:sha1", check_commitments(rec))

    def test_malformed_commitment_named(self):
        rec = [{"player": "p1", "commitment": "not-hex!"}]
        self.assertIn("malformed-commitment:p1", check_commitments(rec))

    def test_missing_player_named(self):
        self.assertIn("missing-player", check_commitments([{"commitment": "a" * 64}]))


if __name__ == "__main__":
    unittest.main()
