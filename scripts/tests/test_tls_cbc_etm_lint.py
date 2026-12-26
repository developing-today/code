import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from tls_cbc_etm_lint import evaluate


def codes(eps):
    return {f["code"] for f in evaluate(eps)}


CBC = "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256"


def ep(**kw):
    base = {
        "name": "legacy",
        "versions": ["TLS1.2"],
        "cipherSuites": [CBC],
        "encryptThenMacRequired": True,
        "cbcRetirementPlan": "retire 2027-Q1",
    }
    base.update(kw)
    return base


class T(unittest.TestCase):
    def test_aead_tls13_clean(self):
        self.assertEqual(
            evaluate(
                [
                    {
                        "name": "api",
                        "versions": ["TLS1.3"],
                        "cipherSuites": ["TLS_AES_256_GCM_SHA384"],
                    }
                ]
            ),
            [],
        )

    def test_cbc_with_etm_and_plan_clean(self):
        self.assertEqual(evaluate([ep()]), [])

    def test_cbc_without_etm(self):
        self.assertEqual(
            codes([ep(encryptThenMacRequired=False)]), {"cbc-without-encrypt-then-mac"}
        )

    def test_etm_fallback_refused(self):
        self.assertEqual(
            codes([ep(encryptThenMacFallback=True)]),
            {"encrypt-then-mac-fallback-allowed"},
        )

    def test_rehandshake_drops_etm(self):
        self.assertEqual(
            codes([ep(rehandshakeResetsEtm=True)]), {"rehandshake-drops-etm-state"}
        )

    def test_insecure_renegotiation(self):
        self.assertEqual(
            codes([ep(renegotiation=True)]), {"insecure-renegotiation-with-cbc"}
        )
        self.assertEqual(
            evaluate([ep(renegotiation=True, secureRenegotiation=True)]), []
        )

    def test_retirement_plan_and_compression(self):
        self.assertEqual(
            codes([ep(cbcRetirementPlan=None, compression=True)]),
            {"cbc-retirement-plan-missing", "tls-compression-enabled"},
        )

    def test_legacy_suites_and_dtls(self):
        got = codes(
            [
                ep(
                    versions=["DTLS1.2"],
                    cipherSuites=["TLS_RSA_WITH_RC4_128_SHA", CBC],
                    encryptThenMacRequired=False,
                )
            ]
        )
        self.assertEqual(got, {"legacy-cipher-suite", "cbc-without-encrypt-then-mac"})


if __name__ == "__main__":
    unittest.main()
