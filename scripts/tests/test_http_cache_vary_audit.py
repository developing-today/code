import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from http_cache_vary_audit import audit_response, audit_variants


class HttpCacheVaryAuditTest(unittest.TestCase):
    def test_authenticated_requires_no_store(self):
        errors, _ = audit_response({}, authenticated=True)
        self.assertEqual(1, len(errors))
        errors, _ = audit_response(
            {"Cache-Control": "private, max-age=60"}, authenticated=True
        )
        self.assertEqual(1, len(errors))  # private still stores
        errors, warnings = audit_response(
            {"Cache-Control": "no-store"}, authenticated=True
        )
        self.assertEqual([], errors)
        self.assertEqual([], warnings)

    def test_authenticated_public_and_set_cookie_public(self):
        errors, _ = audit_response(
            {"Cache-Control": "no-store, public"}, authenticated=True
        )
        self.assertEqual(1, len(errors))
        errors, _ = audit_response(
            {"Cache-Control": "public", "Set-Cookie": "sid=1"}
        )
        self.assertEqual(1, len(errors))

    def test_negotiated_fields_must_be_in_vary(self):
        errors, _ = audit_response(
            {"Vary": "Accept-Encoding"},
            negotiated_fields=["Accept-Encoding", "Accept-Language"],
        )
        self.assertEqual(1, len(errors))
        self.assertIn("accept-language", errors[0])
        errors, _ = audit_response(
            [("vary", "accept-encoding"), ("Vary", "Accept-Language")],
            negotiated_fields=["Accept-Encoding", "Accept-Language"],
        )
        self.assertEqual([], errors)

    def test_vary_star_warns_and_must_stand_alone(self):
        errors, warnings = audit_response(
            {"Vary": "*"}, negotiated_fields=["Accept-Encoding"]
        )
        self.assertEqual([], errors)
        self.assertEqual(1, len(warnings))
        errors, _ = audit_response({"Vary": "*, Accept-Encoding"})
        self.assertEqual(1, len(errors))

    def test_variants_must_share_vary_set(self):
        default = {"Cache-Control": "no-store", "Vary": "Accept-Encoding"}
        variant = {"Cache-Control": "no-store", "Vary": "Accept-Encoding"}
        errors, _ = audit_variants(
            [default, variant],
            authenticated=True,
            negotiated_fields=["Accept-Encoding"],
        )
        self.assertEqual([], errors)
        dropped = {"Cache-Control": "no-store"}
        errors, _ = audit_variants(
            [default, dropped],
            authenticated=True,
            negotiated_fields=["Accept-Encoding"],
        )
        self.assertTrue(any("Vary differs" in e for e in errors))
        self.assertTrue(any("variant 1" in e for e in errors))

    def test_unauthenticated_plain_response_passes(self):
        errors, warnings = audit_response({"Cache-Control": "public, max-age=300"})
        self.assertEqual([], errors)
        self.assertEqual([], warnings)


if __name__ == "__main__":
    unittest.main()
