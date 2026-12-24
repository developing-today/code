import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_build_dir_policy import evaluate, main, render_config


class T(unittest.TestCase):
    def codes(self, c):
        return [f["code"] for f in evaluate(c)]

    def test_recommended_clean(self):
        self.assertEqual(
            evaluate(
                {
                    "target_dir": "target",
                    "build_dir": "build-intermediates",
                    "dep_info_basedir": ".",
                }
            ),
            [],
        )

    def test_missing_build_dir(self):
        self.assertIn(
            "missing-build-dir",
            self.codes({"target_dir": "target", "dep_info_basedir": "."}),
        )

    def test_equal_dirs(self):
        self.assertIn(
            "build-dir-equals-target-dir",
            self.codes(
                {"target_dir": "target", "build_dir": "target", "dep_info_basedir": "."}
            ),
        )

    def test_nested_build_dir(self):
        self.assertIn(
            "build-dir-inside-target-dir",
            self.codes(
                {
                    "target_dir": "target",
                    "build_dir": "target/build",
                    "dep_info_basedir": ".",
                }
            ),
        )

    def test_missing_basedir(self):
        self.assertIn(
            "missing-dep-info-basedir",
            self.codes({"target_dir": "target", "build_dir": "build"}),
        )

    def test_render_and_refuse(self):
        self.assertIn('dep-info-basedir = "."', render_config("target", "build"))
        with self.assertRaises(ValueError):
            render_config("target", "target")

    def test_main(self):
        self.assertEqual(main(), 0)


if __name__ == "__main__":
    unittest.main()
