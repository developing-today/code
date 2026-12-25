"""Overflow-profile audit tests (#27331)."""

import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "check_overflow_profiles.py"
spec = importlib.util.spec_from_file_location("check_overflow_profiles", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class ParseTest(unittest.TestCase):
    def test_release_and_subtable_separated(self):
        profiles = mod.parse_profiles(
            "[profile.release]\nopt-level = 3\n\n"
            "[profile.test.package.blake3]\nopt-level = 3\n"
        )
        self.assertEqual(profiles["release"], {"opt-level": "3"})
        self.assertIn("test.package.blake3", profiles)

    def test_comments_ignored(self):
        profiles = mod.parse_profiles(
            "[profile.release] # shipped\n# overflow-checks = true\nopt-level = 3\n"
        )
        self.assertNotIn("overflow-checks", profiles["release"])


class AuditTest(unittest.TestCase):
    def audit(self, files):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for rel, text in files.items():
                path = root / rel
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            return mod.audit(root)

    def test_missing_setting_is_violation(self):
        violations, _ = self.audit({"Cargo.toml": "[profile.release]\nopt-level = 3\n"})
        self.assertEqual(len(violations), 1)

    def test_explicit_setting_passes(self):
        violations, notes = self.audit(
            {"Cargo.toml": "[profile.release]\noverflow-checks = false\n"}
        )
        self.assertEqual(violations, [])
        self.assertTrue(any("overflow-checks = false" in n for n in notes))

    def test_examples_excluded_and_inherits_noted(self):
        violations, notes = self.audit(
            {
                "examples/x/Cargo.toml": "[profile.release]\nopt-level = 3\n",
                "Cargo.toml": "[profile.release]\noverflow-checks = true\n"
                '[profile.ci]\ninherits = "release"\n',
            }
        )
        self.assertEqual(violations, [])
        self.assertTrue(any("inherits release" in n for n in notes))


if __name__ == "__main__":
    unittest.main()
