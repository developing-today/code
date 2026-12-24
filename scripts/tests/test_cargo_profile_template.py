import copy
import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from cargo_profile_template import (  # noqa: E402
    TEMPLATE,
    resolve_inheritance,
    template_profiles,
    validate,
)


def codes(result):
    return {f["code"] for f in result["findings"]}


class ProfileTemplateTest(unittest.TestCase):
    def test_template_valid(self):
        self.assertTrue(validate(template_profiles())["valid"])

    def test_template_text_has_required_settings(self):
        for needle in (
            "[profile.dist]",
            'inherits = "release"',
            'lto = "thin"',
            'strip = "symbols"',
            "[profile.profiling]",
            'debug = "line-tables-only"',
        ):
            self.assertIn(needle, TEMPLATE)

    def test_dist_inherits_release_opt_level(self):
        eff = resolve_inheritance(template_profiles(), "dist")
        self.assertEqual(eff["opt-level"], 3)
        self.assertEqual(eff["lto"], "thin")
        self.assertNotIn("inherits", eff)

    def test_missing_profile(self):
        profiles = template_profiles()
        del profiles["dist"]
        self.assertIn("missing-profile", codes(validate(profiles)))

    def test_wrong_setting(self):
        profiles = copy.deepcopy(template_profiles())
        profiles["profiling"]["debug"] = True
        self.assertIn("wrong-setting", codes(validate(profiles)))

    def test_inheritance_cycle_and_unknown(self):
        profiles = copy.deepcopy(template_profiles())
        profiles["dist"]["inherits"] = "profiling"
        profiles["profiling"]["inherits"] = "dist"
        self.assertIn("inheritance", codes(validate(profiles)))
        with self.assertRaises(ValueError):
            resolve_inheritance(profiles, "nope")

    def test_implicit_overflow_flagged(self):
        profiles = copy.deepcopy(template_profiles())
        for profile in profiles.values():
            profile.pop("overflow-checks", None)
        self.assertIn("implicit-overflow", codes(validate(profiles)))


if __name__ == "__main__":
    unittest.main()
