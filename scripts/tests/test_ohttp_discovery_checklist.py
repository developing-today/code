import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ohttp_discovery_checklist import validate_ohttp_discovery, discovery_may_be_enabled


def good():
    return {
        "discovery": "svcb",
        "ohttp_svcparam": True,
        "dohpath": "/dns-query{?dns}",
        "gateway_well_known": True,
        "redirect_cache_seconds": 3600,
        "key_fingerprint_dns": "sha256:a",
        "key_fingerprint_https": "sha256:a",
        "key_fetch_partitioned": True,
        "key_fetch_sends_credentials": False,
        "relay_and_target_same_origin": False,
        "key_rotation_overlap": True,
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_ohttp_discovery(good()), [])

    def test_may_enable(self):
        self.assertTrue(discovery_may_be_enabled(good()))

    def test_static_skips(self):
        self.assertEqual(validate_ohttp_discovery({"discovery": "static"}), [])

    def test_missing_svcparam(self):
        self.assertIn(
            "missing-ohttp-svcparam",
            validate_ohttp_discovery(dict(good(), ohttp_svcparam=False)),
        )

    def test_dohpath_template(self):
        self.assertIn(
            "dohpath-missing-dns-template",
            validate_ohttp_discovery(dict(good(), dohpath="/dns-query")),
        )

    def test_ttl_too_long(self):
        self.assertIn(
            "redirect-cache-ttl-too-long",
            validate_ohttp_discovery(dict(good(), redirect_cache_seconds=999999)),
        )

    def test_key_mismatch(self):
        self.assertIn(
            "key-fingerprint-mismatch",
            validate_ohttp_discovery(dict(good(), key_fingerprint_https="sha256:b")),
        )

    def test_credentials(self):
        self.assertIn(
            "key-fetch-sends-credentials",
            validate_ohttp_discovery(dict(good(), key_fetch_sends_credentials=True)),
        )

    def test_same_origin(self):
        self.assertIn(
            "relay-target-same-origin",
            validate_ohttp_discovery(dict(good(), relay_and_target_same_origin=True)),
        )


if __name__ == "__main__":
    unittest.main()
