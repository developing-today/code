import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from cargo_cooldown_lint_policy import evaluate, parse_cooldown_days  # noqa: E402

CONFIG = ('[registry]\nglobal-min-publish-age = "7 days"\n'
          '[build]\nwarnings = "deny"\n')
MANIFEST = '[lints.cargo]\nunused_dependencies = "warn"\n'


def codes(result):
    return {f["code"] for f in result["findings"]}


class CooldownLintPolicyTest(unittest.TestCase):
    def test_parse_durations(self):
        self.assertEqual(parse_cooldown_days("7 days"), 7.0)
        self.assertEqual(parse_cooldown_days("48 hours"), 2.0)
        self.assertEqual(parse_cooldown_days("2 weeks"), 14.0)
        self.assertEqual(parse_cooldown_days(3), 3.0)
        self.assertIsNone(parse_cooldown_days("soon"))
        self.assertIsNone(parse_cooldown_days(-1))

    def test_full_adoption(self):
        r = evaluate(CONFIG, manifests={"Cargo.toml": MANIFEST},
                     security_override_documented=True)
        self.assertTrue(r["adopted"], r)
        self.assertEqual(r["cooldown_days"], 7.0)

    def test_cooldown_without_override(self):
        r = evaluate(CONFIG, manifests={"Cargo.toml": MANIFEST})
        self.assertIn("no-security-override", codes(r))

    def test_no_cooldown_and_zero(self):
        self.assertIn("no-cooldown", codes(evaluate("")))
        zero = '[registry]\nglobal-min-publish-age = "0 days"\n'
        self.assertIn("zero-cooldown", codes(evaluate(zero)))

    def test_flag_only_warnings(self):
        r = evaluate("", ci_flags=["-Dwarnings"])
        self.assertIn("flag-only-dwarnings", codes(r))

    def test_redundant_dwarnings(self):
        r = evaluate(CONFIG, ci_flags=["-Dwarnings"],
                     security_override_documented=True)
        self.assertIn("redundant-dwarnings", codes(r))

    def test_manifest_lint_rollout(self):
        r = evaluate(CONFIG, security_override_documented=True,
                     manifests={"a/Cargo.toml": "",
                                "b/Cargo.toml":
                                '[lints.cargo]\n'
                                'unused_dependencies = "allow"\n',
                                "c/Cargo.toml": ""},
                     exceptions=("c/Cargo.toml",))
        self.assertIn("missing-unused-deps-lint", codes(r))
        self.assertIn("noop-unused-deps-lint", codes(r))
        flagged = {f.get("manifest") for f in r["findings"]}
        self.assertNotIn("c/Cargo.toml", flagged)


if __name__ == "__main__":
    unittest.main()
