import sys, unittest

sys.path.insert(0, "scripts")
from jwt_alg_allowlist_guard import audit


def v(**kw):
    d = {
        "name": "oidc",
        "allowed_algs": ["RS256"],
        "key_type": "rsa",
        "expected_typ": "JWT",
        "leeway_seconds": 60,
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit([v()]), [])

    def test_none(self):
        self.assertTrue(any("none" in f for f in audit([v(allowed_algs=["none"])])))

    def test_empty(self):
        self.assertTrue(any("allowlist" in f for f in audit([v(allowed_algs=[])])))

    def test_rs_hs_confusion(self):
        self.assertTrue(
            any("confusion" in f for f in audit([v(allowed_algs=["HS256"])]))
        )

    def test_mixed_families(self):
        self.assertTrue(
            any(
                "mixes" in f
                for f in audit([v(allowed_algs=["RS256", "ES256"], key_type="")])
            )
        )

    def test_typ_and_nested(self):
        self.assertTrue(any("typ" in f for f in audit([v(expected_typ=None)])))
        self.assertTrue(any("nested" in f for f in audit([v(nested=True)])))

    def test_crit_exp_leeway(self):
        self.assertTrue(audit([v(reject_unknown_crit=False)]))
        self.assertTrue(audit([v(require_exp=False)]))
        self.assertTrue(any("leeway" in f for f in audit([v(leeway_seconds=3600)])))

    def test_kid_path(self):
        self.assertTrue(any("kid" in f for f in audit([v(kid_trusted_as_path=True)])))


if __name__ == "__main__":
    unittest.main()
