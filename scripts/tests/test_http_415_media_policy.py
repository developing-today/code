import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from http_415_media_policy import *


class T(unittest.TestCase):
    def test_accepted_type_and_encoding_proceeds(self):
        d = decide(
            "POST",
            "application/json; charset=utf-8",
            "gzip",
            ["application/json"],
            ["identity", "gzip"],
            ["utf-8"],
        )
        self.assertIsNone(d["status"])

    def test_type_mismatch_415_with_accept_hint(self):
        d = decide("POST", "text/csv", None, ["application/json"])
        self.assertEqual(d["status"], 415)
        self.assertEqual(d["headers"]["Accept"], "application/json")

    def test_coding_mismatch_415_with_accept_encoding_hint(self):
        d = decide(
            "PUT", "application/json", "br", ["application/json"], ["identity", "gzip"]
        )
        self.assertEqual(d["status"], 415)
        self.assertIn("gzip", d["headers"]["Accept-Encoding"])

    def test_missing_content_type_never_guessed(self):
        d = decide("POST", None, None, ["application/json"])
        self.assertEqual(d["status"], 415)

    def test_identity_always_acceptable(self):
        d = decide("PATCH", "application/json", "identity", ["application/json"], [])
        self.assertIsNone(d["status"])

    def test_stacked_coding_needs_every_layer(self):
        d = decide(
            "POST",
            "application/json",
            "gzip, br",
            ["application/json"],
            ["identity", "gzip"],
        )
        self.assertEqual(d["status"], 415)

    def test_bad_charset_415_and_safe_method_skipped(self):
        d = decide(
            "POST",
            "application/json; charset=latin1",
            None,
            ["application/json"],
            ["identity"],
            ["utf-8"],
        )
        self.assertEqual(d["status"], 415)
        self.assertIsNone(
            decide("GET", None, None, ["application/json"], has_body=False)["status"]
        )

    def test_audit_handler_config(self):
        good = {
            "check_order": "media-before-body",
            "mismatch_status": 415,
            "accept_hint": True,
            "accept_encoding_hint": True,
        }
        self.assertEqual(audit_handler_config(good), [])
        bad = dict(good, mismatch_status=400, guess_missing_content_type=True)
        self.assertEqual(len(audit_handler_config(bad)), 2)


if __name__ == "__main__":
    unittest.main()
