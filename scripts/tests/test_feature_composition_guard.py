import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from feature_composition_guard import (
    catalogue_findings, default_leak_findings, resolve)

class T(unittest.TestCase):
    def test_catalogue_sound(self):
        self.assertEqual(catalogue_findings(), [])
    def test_minimal_is_core_only(self):
        self.assertEqual(resolve("minimal").features, frozenset({"core"}))
    def test_web_resolves_transitively(self):
        features = resolve("web").features
        self.assertTrue({"web-shell", "shell", "core", "roc-apps",
                         "roc-composer"} <= features)
        self.assertNotIn("multiplayer", features)
    def test_roc_composer_is_a_feature(self):
        self.assertIn("roc-composer", resolve("native").features)
        findings = catalogue_findings({"core": frozenset()},
                                      {"minimal": frozenset({"core"})})
        self.assertTrue(any("Roc composer" in f for f in findings))
    def test_unknown_profile_named(self):
        resolution = resolve("huge")
        self.assertTrue(resolution.findings)
        self.assertEqual(resolution.features, frozenset())
    def test_unknown_feature_named_not_dropped(self):
        findings = catalogue_findings(
            {"core": frozenset({"ghost"})},
            {"minimal": frozenset({"core"})})
        self.assertTrue(any("ghost" in f for f in findings))
    def test_default_leak_named(self):
        findings = default_leak_findings("minimal", {"core", "multiplayer"})
        self.assertTrue(any("leaked" in f for f in findings))
    def test_missing_profile_feature_named(self):
        findings = default_leak_findings("web", {"core"})
        self.assertTrue(any("missing" in f for f in findings))
        exact = set(resolve("web").features)
        self.assertEqual(default_leak_findings("web", exact), [])

if __name__ == "__main__":
    unittest.main()
