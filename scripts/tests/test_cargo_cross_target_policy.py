import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from cargo_cross_target_policy import evaluate, generate_config  # noqa: E402


def codes(result):
    return {f["code"] for f in result["findings"]}


class CrossTargetPolicyTest(unittest.TestCase):
    def test_nightly_adopted(self):
        r = evaluate(
            [
                {
                    "name": "app",
                    "target": "aarch64-unknown-linux-gnu",
                    "build_std": ["std", "panic_abort"],
                }
            ],
            channel="nightly",
            rust_src_installed=True,
        )
        self.assertEqual(r["decision"], "adopted")

    def test_stable_blocked(self):
        r = evaluate([{"name": "app", "target": "x86_64-unknown-linux-gnu"}])
        self.assertIn("nightly-only", codes(r))

    def test_bad_triple(self):
        r = evaluate([{"name": "app", "target": "linux"}], channel="nightly")
        self.assertIn("bad-triple", codes(r))

    def test_host_only_cross(self):
        r = evaluate(
            [{"name": "gen", "target": "aarch64-apple-darwin", "host_only": True}],
            channel="nightly",
        )
        self.assertIn("host-only-cross", codes(r))

    def test_build_std_needs_rust_src_and_panic(self):
        r = evaluate(
            [
                {
                    "name": "app",
                    "target": "aarch64-unknown-linux-gnu",
                    "build_std": ["std"],
                }
            ],
            channel="nightly",
        )
        self.assertIn("missing-rust-src", codes(r))
        self.assertIn("implicit-panic", codes(r))

    def test_artifact_collision(self):
        r = evaluate(
            [
                {
                    "name": "a",
                    "target": "aarch64-unknown-linux-gnu",
                    "artifact_dep": "tool",
                },
                {
                    "name": "b",
                    "target": "x86_64-unknown-linux-gnu",
                    "artifact_dep": "tool",
                },
            ],
            channel="nightly",
        )
        self.assertIn("artifact-target-collision", codes(r))

    def test_generate_config(self):
        text = generate_config(
            [
                {
                    "name": "app",
                    "target": "aarch64-unknown-linux-gnu",
                    "build_std": ["std", "panic_unwind"],
                }
            ]
        )
        self.assertIn("build-std=std,panic_unwind", text)
        self.assertIn("aarch64-unknown-linux-gnu", text)


if __name__ == "__main__":
    unittest.main()
