import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from android_keystore_ed25519_evidence import evaluate, _good


class TestEvidence(unittest.TestCase):
    def test_real_device_confirms(self):
        self.assertEqual(evaluate(_good())["verdict"], "confirmed")

    def test_emulator_narrows(self):
        self.assertEqual(evaluate(_good(device_kind="emulator"))["verdict"], "narrowed")

    def test_software_fallback_rejects(self):
        self.assertEqual(evaluate(_good(software_fallback=True))["verdict"], "rejected")

    def test_old_api_rejects(self):
        self.assertEqual(evaluate(_good(api_level=32))["verdict"], "rejected")

    def test_unproven_sign_verify_rejects(self):
        self.assertEqual(evaluate(_good(sign_verify_ok=False))["verdict"], "rejected")

    def test_bad_fingerprint_rejects(self):
        self.assertEqual(
            evaluate(_good(public_key_sha256="xyz"))["verdict"], "rejected"
        )

    def test_wrong_algorithm_rejects(self):
        self.assertEqual(evaluate(_good(algorithm="EC"))["verdict"], "rejected")

    def test_empty_record_rejects(self):
        self.assertEqual(evaluate({})["verdict"], "rejected")
        self.assertEqual(evaluate(None)["verdict"], "rejected")


if __name__ == "__main__":
    unittest.main()
