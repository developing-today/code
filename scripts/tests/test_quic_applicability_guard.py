import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from quic_applicability_guard import audit_quic_profile, profile_is_sound


def good():
    return {
        "quic_enabled": True,
        "udp_path_verified": True,
        "tcp_fallback": True,
        "tcp_fallback_tested": True,
        "zero_rtt_enabled": True,
        "early_data_methods": ["GET"],
        "replay_protection": "replay-cache",
        "max_early_data_bytes": 4096,
        "version_negotiation": True,
        "connection_migration": False,
        "migration_privacy_reviewed": False,
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit_quic_profile(good()), [])

    def test_sound(self):
        self.assertTrue(profile_is_sound(good()))

    def test_no_fallback(self):
        self.assertIn(
            "no-tcp-fallback", audit_quic_profile(dict(good(), tcp_fallback=False))
        )

    def test_untested_fallback(self):
        self.assertIn(
            "tcp-fallback-untested",
            audit_quic_profile(dict(good(), tcp_fallback_tested=False)),
        )

    def test_udp_blocked_no_fallback(self):
        codes = audit_quic_profile(
            dict(good(), udp_path_verified=False, tcp_fallback=False)
        )
        self.assertIn("udp-blocked-and-no-fallback", codes)

    def test_post_early_data(self):
        self.assertIn(
            "non-idempotent-early-data:POST",
            audit_quic_profile(dict(good(), early_data_methods=["POST"])),
        )

    def test_no_replay_protection(self):
        self.assertIn(
            "zero-rtt-without-replay-protection",
            audit_quic_profile(dict(good(), replay_protection=None)),
        )

    def test_unbounded_early_data(self):
        self.assertIn(
            "early-data-unbounded",
            audit_quic_profile(dict(good(), max_early_data_bytes=None)),
        )

    def test_migration_review(self):
        self.assertIn(
            "migration-without-privacy-review",
            audit_quic_profile(dict(good(), connection_migration=True)),
        )


if __name__ == "__main__":
    unittest.main()
