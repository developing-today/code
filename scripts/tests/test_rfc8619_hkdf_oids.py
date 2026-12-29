import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc8619_hkdf_oids.py"
spec = importlib.util.spec_from_file_location("rfc8619_hkdf_oids", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


SHA256 = "1.2.840.113549.1.9.16.3.28"
SHA384 = "1.2.840.113549.1.9.16.3.29"
SHA512 = "1.2.840.113549.1.9.16.3.30"


class AlgorithmIdentifierTest(unittest.TestCase):
    def test_absent_parameters_accepted(self):
        for oid in (SHA256, SHA384, SHA512):
            self.assertEqual(mod.check_algorithm_identifier(oid), [])

    def test_explicit_null_rejected(self):
        errors = mod.check_algorithm_identifier(SHA256, mod.EXPLICIT_NULL)
        self.assertTrue(any("absent" in e for e in errors))

    def test_other_parameters_rejected(self):
        self.assertTrue(mod.check_algorithm_identifier(SHA512, b"\x05\x00"))

    def test_unknown_oid(self):
        self.assertTrue(mod.check_algorithm_identifier("1.2.3.4"))


class PairingTest(unittest.TestCase):
    def test_matched_levels(self):
        self.assertEqual(mod.check_security_pairing(SHA256, 128), [])
        self.assertEqual(mod.check_security_pairing(SHA384, 192), [])
        self.assertEqual(mod.check_security_pairing(SHA512, 256), [])

    def test_weak_hash_for_level_rejected(self):
        self.assertTrue(mod.check_security_pairing(SHA256, 192))
        self.assertTrue(mod.check_security_pairing(SHA384, 256))

    def test_stronger_hash_accepted(self):
        self.assertEqual(mod.check_security_pairing(SHA512, 128), [])


if __name__ == "__main__":
    unittest.main()
