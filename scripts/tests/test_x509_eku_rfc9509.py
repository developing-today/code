import sys, os, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from x509_eku_rfc9509 import validate, PURPOSES, ANY_EKU, self_check


class T(unittest.TestCase):
    def test_self(self):
        self.assertTrue(self_check())

    def test_oids(self):
        self.assertEqual(PURPOSES["id-kp-jwt"]["oid"], "1.3.6.1.5.5.7.3.37")
        self.assertEqual(
            PURPOSES["id-kp-httpContentEncrypt"]["oid"], "1.3.6.1.5.5.7.3.38"
        )
        self.assertEqual(
            PURPOSES["id-kp-oauthAccessTokenSigning"]["oid"], "1.3.6.1.5.5.7.3.39"
        )

    def test_missing_eku(self):
        self.assertTrue(
            validate({"eku": None, "key_usage": ["digitalSignature"]}, "id-kp-jwt")
        )

    def test_any_eku(self):
        self.assertTrue(
            validate({"eku": [ANY_EKU], "key_usage": ["digitalSignature"]}, "id-kp-jwt")
        )

    def test_jwt_jwe_ku(self):
        cert = {"eku": [PURPOSES["id-kp-jwt"]["oid"]], "key_usage": ["keyEncipherment"]}
        self.assertEqual(validate(cert, "id-kp-jwt"), [])

    def test_http_needs_key_encipherment(self):
        cert = {
            "eku": [PURPOSES["id-kp-httpContentEncrypt"]["oid"]],
            "key_usage": ["digitalSignature"],
        }
        self.assertTrue(validate(cert, "id-kp-httpContentEncrypt"))

    def test_oauth_signing(self):
        cert = {
            "eku": [PURPOSES["id-kp-oauthAccessTokenSigning"]["oid"]],
            "key_usage": ["nonRepudiation"],
        }
        self.assertEqual(validate(cert, "id-kp-oauthAccessTokenSigning"), [])

    def test_wrong_purpose_present(self):
        cert = {
            "eku": [PURPOSES["id-kp-jwt"]["oid"]],
            "key_usage": ["digitalSignature"],
        }
        self.assertTrue(validate(cert, "id-kp-oauthAccessTokenSigning"))


if __name__ == "__main__":
    unittest.main()
