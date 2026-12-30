import sys, os, unittest, hmac

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from pkcs12_pbmac1_rfc9879 import (
    encode_password,
    validate_params,
    derive_key,
    verify_pbmac1,
    self_check,
    MIN_ITERATIONS,
)

SALT = b"\x01" * 16
DATA = b"authenticated-safe"


class T(unittest.TestCase):
    def test_self(self):
        self.assertTrue(self_check())

    def test_utf8_no_terminator(self):
        self.assertEqual(encode_password("päss"), "päss".encode("utf-8"))
        self.assertFalse(encode_password("abc").endswith(b"\x00"))

    def test_bom_and_nul_rejected(self):
        with self.assertRaises(ValueError):
            encode_password("\ufeffabc")
        with self.assertRaises(ValueError):
            encode_password("abc\x00")
        with self.assertRaises(ValueError):
            encode_password("")

    def test_weak_digests_rejected(self):
        self.assertTrue(validate_params("sha1", MIN_ITERATIONS))
        self.assertTrue(validate_params("SHA-1", MIN_ITERATIONS))
        self.assertTrue(validate_params("md5", MIN_ITERATIONS))
        self.assertEqual(validate_params("sha256", MIN_ITERATIONS), [])

    def test_iterations_and_key_length(self):
        self.assertTrue(validate_params("sha256", 1))
        self.assertTrue(validate_params("sha256", MIN_ITERATIONS, key_length=16))
        self.assertEqual(validate_params("sha512", MIN_ITERATIONS, key_length=64), [])

    def test_verify_ok(self):
        mac = hmac.new(derive_key("pw", SALT, MIN_ITERATIONS), DATA, "sha256").digest()
        self.assertTrue(verify_pbmac1("pw", SALT, MIN_ITERATIONS, DATA, mac))

    def test_negative_vectors_fail(self):
        mac = hmac.new(derive_key("pw", SALT, MIN_ITERATIONS), DATA, "sha256").digest()
        self.assertFalse(verify_pbmac1("pw\x00", SALT, MIN_ITERATIONS, DATA, mac))
        self.assertFalse(verify_pbmac1("\ufeffpw", SALT, MIN_ITERATIONS, DATA, mac))
        self.assertFalse(verify_pbmac1("pw", SALT, MIN_ITERATIONS, DATA, bytes(32)))
        self.assertFalse(verify_pbmac1("pw", SALT, MIN_ITERATIONS, b"tampered", mac))

    def test_weak_params_never_verify(self):
        self.assertFalse(
            verify_pbmac1("pw", SALT, MIN_ITERATIONS, DATA, b"\x00" * 20, digest="sha1")
        )
        with self.assertRaises(ValueError):
            derive_key("pw", SALT, MIN_ITERATIONS, digest="sha1")


if __name__ == "__main__":
    unittest.main()
