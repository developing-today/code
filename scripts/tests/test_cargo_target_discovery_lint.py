import sys, unittest

sys.path.insert(0, "scripts")
from cargo_target_discovery_lint import lint


def msgs(manifest, files=()):
    return [m for _, m in lint(manifest, files)]


class T(unittest.TestCase):
    def test_clean_single_bin(self):
        m = {
            "package": {
                "name": "x",
                "autobins": False,
                "autoexamples": False,
                "autotests": False,
                "autobenches": False,
            },
            "bin": [{"name": "x", "path": "src/main.rs"}],
        }
        self.assertEqual(lint(m, ["src/main.rs"]), [])

    def test_multi_bin_no_default_run(self):
        m = {"package": {"name": "x"}, "bin": [{"name": "a"}, {"name": "b"}]}
        self.assertTrue(any("default-run" in x for x in msgs(m)))

    def test_default_run_satisfies(self):
        m = {
            "package": {
                "name": "x",
                "default-run": "a",
                "autobins": False,
                "autoexamples": False,
                "autotests": False,
                "autobenches": False,
            },
            "bin": [{"name": "a"}, {"name": "b"}],
        }
        self.assertEqual(lint(m), [])

    def test_default_run_unknown(self):
        m = {"package": {"name": "x", "default-run": "nope"}, "bin": [{"name": "a"}]}
        self.assertTrue(any("names no" in x for x in msgs(m)))

    def test_stray_autobin_flagged(self):
        m = {"package": {"name": "x"}}
        self.assertTrue(any("stray" in x for x in msgs(m, ["src/bin/stray.rs"])))

    def test_autobins_false_silences(self):
        m = {
            "package": {
                "name": "x",
                "autobins": False,
                "autoexamples": False,
                "autotests": False,
                "autobenches": False,
            }
        }
        self.assertEqual(lint(m, ["src/bin/stray.rs"]), [])

    def test_required_features_undeclared(self):
        m = {
            "package": {"name": "x"},
            "features": {},
            "bin": [{"name": "a", "required-features": ["cli"]}],
        }
        self.assertTrue(any("undeclared feature" in x for x in msgs(m)))

    def test_feature_named_bin_needs_guard(self):
        m = {
            "package": {"name": "x"},
            "features": {"cli": []},
            "bin": [{"name": "cli"}],
        }
        self.assertTrue(any("required-features guard" in x for x in msgs(m)))


if __name__ == "__main__":
    unittest.main()
