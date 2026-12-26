import sys, unittest

sys.path.insert(0, "scripts")
from hkdf_domain_separation_guard import audit


def site(**kw):
    d = {
        "name": "a",
        "info": "id/envelope/v1",
        "purpose": "envelope",
        "extract_order": "salt,ikm",
        "hash": "sha256",
        "output_len": 32,
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit([site()]), [])

    def test_empty_info(self):
        self.assertTrue(any("empty" in f for f in audit([site(info="")])))

    def test_generic_info(self):
        self.assertTrue(any("generic" in f for f in audit([site(info="key")])))

    def test_unstructured(self):
        self.assertTrue(
            any("structured" in f for f in audit([site(info="envelopekey")]))
        )

    def test_reuse_across_purposes(self):
        f = audit([site(), site(name="b", purpose="backup")])
        self.assertTrue(any("reused" in x for x in f))

    def test_swapped_extract(self):
        self.assertTrue(
            any("order" in f for f in audit([site(extract_order="ikm,salt")]))
        )

    def test_password_needs_argon2id(self):
        self.assertTrue(
            any("Argon2id" in f for f in audit([site(purpose="password-hash")]))
        )
        self.assertEqual(audit([site(purpose="password-hash", kdf="argon2id")]), [])

    def test_bounds_and_secret(self):
        self.assertTrue(any("output_len" in f for f in audit([site(output_len=99999)])))
        self.assertTrue(
            any("secret" in f for f in audit([site(info_contains_secret=True)]))
        )


if __name__ == "__main__":
    unittest.main()
