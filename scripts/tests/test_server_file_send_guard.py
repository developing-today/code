import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from server_file_send_guard import evaluate

OK = {
    "sender_identity_verified": True,
    "recipient_identity_verified": True,
    "envelope_transport": True,
    "content_hash_verified": True,
    "recipient_authorized": True,
    "max_bytes": 1048576,
    "replay_protected": True,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_sender(self):
        self.assertIn(
            "sender-identity-unverified",
            evaluate(dict(OK, sender_identity_verified=False)),
        )

    def test_recipient_id(self):
        self.assertIn(
            "recipient-identity-unverified",
            evaluate(dict(OK, recipient_identity_verified=False)),
        )

    def test_envelope(self):
        self.assertIn(
            "envelope-transport-missing", evaluate(dict(OK, envelope_transport=False))
        )

    def test_intermediary(self):
        self.assertIn(
            "client-intermediary-required",
            evaluate(dict(OK, client_intermediary_required=True)),
        )

    def test_hash(self):
        self.assertIn(
            "content-hash-unverified", evaluate(dict(OK, content_hash_verified=False))
        )

    def test_unauthorized(self):
        self.assertIn(
            "recipient-unauthorized", evaluate(dict(OK, recipient_authorized=False))
        )

    def test_unbounded_replay(self):
        self.assertIn("unbounded-transfer", evaluate(dict(OK, max_bytes=None)))
        self.assertIn("replay-unprotected", evaluate(dict(OK, replay_protected=False)))


if __name__ == "__main__":
    unittest.main()
