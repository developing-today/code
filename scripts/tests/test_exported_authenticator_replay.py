"""Exported Authenticator replay tests (#25934)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "exported_authenticator_replay.py"
spec = importlib.util.spec_from_file_location("exported_authenticator_replay", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class ExportedAuthenticatorReplayTest(unittest.TestCase):
    def test_tls13_accept_then_replay_rejected(self):
        v = mod.Verifier()
        v.open_connection("c", "1.3")
        self.assertTrue(v.accept("c", b"ctx")[0])
        accepted, reason = v.accept("c", b"ctx")
        self.assertFalse(accepted)
        self.assertIn("replayed", reason)

    def test_tls12_requires_session_hash(self):
        v = mod.Verifier()
        v.open_connection("no-ems", "1.2", session_hash_negotiated=False)
        self.assertFalse(v.accept("no-ems", b"ctx")[0])
        v.open_connection("ems", "1.2", session_hash_negotiated=True)
        self.assertTrue(v.accept("ems", b"ctx")[0])

    def test_old_tls_rejected(self):
        v = mod.Verifier()
        v.open_connection("c", "1.1", session_hash_negotiated=True)
        self.assertFalse(v.accept("c", b"ctx")[0])

    def test_rejected_presentation_does_not_burn_context(self):
        v = mod.Verifier()
        v.open_connection("c", "1.2", session_hash_negotiated=False)
        self.assertFalse(v.accept("c", b"ctx")[0])
        v.close_connection("c")
        v.open_connection("c", "1.3")
        self.assertTrue(v.accept("c", b"ctx")[0])

    def test_contexts_are_per_connection(self):
        v = mod.Verifier()
        v.open_connection("a", "1.3")
        v.open_connection("b", "1.3")
        self.assertTrue(v.accept("a", b"same")[0])
        self.assertTrue(v.accept("b", b"same")[0])

    def test_empty_and_oversized_contexts(self):
        v = mod.Verifier()
        v.open_connection("c", "1.3")
        self.assertFalse(v.accept("c", b"")[0])
        self.assertFalse(v.accept("c", b"x" * 256)[0])
        self.assertTrue(v.accept("c", b"x" * 255)[0])

    def test_store_full_refuses_rather_than_forgets(self):
        v = mod.Verifier(max_contexts_per_connection=2)
        v.open_connection("c", "1.3")
        self.assertTrue(v.accept("c", b"1")[0])
        self.assertTrue(v.accept("c", b"2")[0])
        self.assertFalse(v.accept("c", b"3")[0])
        self.assertFalse(v.accept("c", b"1")[0])  # still remembered

    def test_unknown_and_closed_connection(self):
        v = mod.Verifier()
        self.assertFalse(v.accept("nope", b"ctx")[0])
        v.open_connection("c", "1.3")
        v.close_connection("c")
        self.assertFalse(v.accept("c", b"ctx")[0])


if __name__ == "__main__":
    unittest.main()
