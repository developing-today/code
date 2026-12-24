"""PKCS #5 PBKDF2 bounds tests (#27429). Oracle: RFC 8018 + policy."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "pkcs5_pbkdf2_bounds.py"
spec = importlib.util.spec_from_file_location("pkcs5_pbkdf2_bounds", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class BoundsTest(unittest.TestCase):
    def test_legacy_rejected_on_new_writes(self):
        for algorithm in ("PBKDF1", "pbes1", "PBES-1"):
            with self.subTest(algorithm=algorithm):
                with self.assertRaises(mod.LegacyAlgorithmRejected):
                    mod.validate_new_write(algorithm, mod.ITERATION_FLOOR)

    def test_floor_boundary(self):
        with self.assertRaises(mod.IterationBoundViolation):
            mod.validate_new_write("pbkdf2", mod.ITERATION_FLOOR - 1)
        mod.validate_new_write("pbkdf2", mod.ITERATION_FLOOR)  # no raise

    def test_ceiling_boundary(self):
        mod.validate_new_write("pbes2", mod.ITERATION_CEILING)
        with self.assertRaises(mod.IterationBoundViolation):
            mod.validate_new_write("pbes2", mod.ITERATION_CEILING + 1)
        mod.validate_untrusted_decode("pbkdf2", mod.ITERATION_CEILING)
        with self.assertRaises(mod.IterationBoundViolation):
            mod.validate_untrusted_decode("pbkdf2", mod.ITERATION_CEILING + 1)

    def test_errors_distinguishable(self):
        self.assertFalse(issubclass(mod.LegacyAlgorithmRejected,
                                    mod.IterationBoundViolation))
        self.assertFalse(issubclass(mod.IterationBoundViolation,
                                    mod.LegacyAlgorithmRejected))

    def test_legacy_decode_warns_not_breaks(self):
        warnings = mod.validate_untrusted_decode("pbes1", 1000)
        self.assertEqual(len(warnings), 1)
        self.assertIn("legacy", warnings[0])
        # Ceiling still applies to legacy material.
        with self.assertRaises(mod.IterationBoundViolation):
            mod.validate_untrusted_decode("pbkdf1", mod.ITERATION_CEILING + 1)
        with self.assertRaises(mod.IterationBoundViolation):
            mod.validate_untrusted_decode("pbkdf2", 0)

    def test_subfloor_decode_warns(self):
        warnings = mod.validate_untrusted_decode(
            "pbkdf2", mod.ITERATION_FLOOR - 1)
        self.assertEqual(len(warnings), 1)
        self.assertEqual(mod.validate_untrusted_decode(
            "pbkdf2", mod.ITERATION_FLOOR), ())

    def test_derive_new_enforces_and_derives(self):
        with self.assertRaises(mod.IterationBoundViolation):
            mod.derive_new(b"pw", b"salt", mod.ITERATION_FLOOR - 1)
        derived = mod.derive_new(b"pw", b"salt", mod.ITERATION_FLOOR)
        self.assertEqual(len(derived), 32)
        self.assertEqual(
            derived, mod.derive_new(b"pw", b"salt", mod.ITERATION_FLOOR))


if __name__ == "__main__":
    unittest.main()
