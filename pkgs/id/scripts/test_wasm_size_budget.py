"""Oracle for the shared WASM size budget (#26091).

Runs examples/wasm-size-budget.sh against synthetic bundles: a bundle at
the ceiling passes, one byte over fails with app, size and ceiling, the
override file and ROC_WASM_BUDGET_BYTES raise a ceiling, and malformed
calls are refused. It also checks that every web build script reaches
the helper, either directly or through a reviewed shared builder.
"""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ID_ROOT = Path(__file__).resolve().parents[1]
HELPER = ID_ROOT / "examples" / "wasm-size-budget.sh"
OVERRIDES = ID_ROOT / "examples" / "wasm-size-budgets.txt"


def run(*args, env=None):
    script = f'source "{HELPER}"; wasm_size_budget "$@"'
    # Nix supplies bash, awk and coreutils through store paths. Isolate
    # each case from any caller-provided budget while retaining those tools.
    child_env = {"PATH": os.environ["PATH"], **(env or {})}
    return subprocess.run(["bash", "-c", script, "budget", *args], capture_output=True, text=True,
                          env=child_env, check=False)


class WasmSizeBudget(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def bundle(self, size):
        path = self.dir / f"b{size}.wasm"
        path.write_bytes(b"\0" * size)
        return str(path)

    def test_default_ceiling_is_inclusive(self):
        ok = run("tiny-app", self.bundle(409600))
        self.assertEqual(ok.returncode, 0, ok.stderr)
        self.assertIn("409600 of 409600 bytes (default)", ok.stdout)
        over = run("tiny-app", self.bundle(409601))
        self.assertEqual(over.returncode, 1)
        self.assertIn("tiny-app is 409601 bytes, over its 409600-byte ceiling (default)", over.stderr)

    def test_environment_override_and_bad_values(self):
        env = {"ROC_WASM_BUDGET_BYTES": "500000"}
        result = run("tiny-app", self.bundle(409601), env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("409601 of 500000 bytes (ROC_WASM_BUDGET_BYTES)", result.stdout)
        env["ROC_WASM_BUDGET_BYTES"] = "lots"
        self.assertEqual(run("tiny-app", self.bundle(10), env=env).returncode, 2)

    def test_release_mode_warns_up_to_twice_the_ceiling(self):
        env = {"ID_WASM_BUDGET_WARN": "1"}
        for size in (409601, 819200):
            over = run("tiny-app", self.bundle(size), env=env)
            self.assertEqual(over.returncode, 0, over.stderr)
            self.assertIn(f"warning: tiny-app is {size} bytes, over its 409600-byte ceiling", over.stderr)
        self.assertEqual(run("tiny-app", self.bundle(819201), env=env).returncode, 1)
        quiet = run("tiny-app", self.bundle(409600), env=env)
        self.assertNotIn("warning", quiet.stderr)
        self.assertEqual(run("tiny-app", self.bundle(409601), env={"ID_WASM_BUDGET_WARN": "0"}).returncode, 1)

    def test_reviewed_override_rows_apply_per_app(self):
        rows = [line.split() for line in OVERRIDES.read_text().splitlines() if line and not line.startswith("#")]
        self.assertTrue(rows, "the override file lists the apps measured over the default")
        for row in rows:
            self.assertGreater(int(row[1]), 409600, row)
            self.assertTrue((ID_ROOT / "apps" / row[0] / "app.toml").is_file(), f"{row[0]} is not an app")
        app, ceiling = rows[0][0], int(rows[0][1])
        self.assertEqual(run(app, self.bundle(409601)).returncode, 0)
        self.assertIn("(override)", run(app, self.bundle(10)).stdout)
        self.assertEqual(len({row[0] for row in rows}), len(rows), "one row per app")
        self.assertGreater(ceiling, 0)

    def test_reviewed_ceilings_use_measured_size_and_bounded_headroom(self):
        # Between 10% and 20% above the measured bundle, rounded up to a
        # 64 KiB page: the reviewed rule (10%) and the fleet's budget bumper
        # (15%) both pass, and a ceiling far above its measurement fails.
        page = 64 * 1024
        for line in OVERRIDES.read_text().splitlines():
            if not line or line.startswith("#"):
                continue
            app, ceiling, _, label, size, *_ = line.split()
            with self.subTest(app=app):
                self.assertEqual(label, "measured")
                low = (int(size) * 11 + 10 * page - 1) // (10 * page) * page
                high = (int(size) * 12 + 10 * page - 1) // (10 * page) * page
                self.assertEqual(int(ceiling) % page, 0)
                self.assertGreaterEqual(int(ceiling), low)
                self.assertLessEqual(int(ceiling), high)

    def test_missing_bundle_and_bad_calls(self):
        self.assertEqual(run("tiny-app", str(self.dir / "none.wasm")).returncode, 1)
        self.assertEqual(run("tiny-app").returncode, 2)

    def test_every_web_build_reaches_the_helper(self):
        midway = (ID_ROOT / "scripts" / "build-midway.sh").read_text()
        self.assertIn("wasm_size_budget", midway)
        compact = "examples/roc-web-wasm/build-compact.sh"
        self.assertIn('wasm_size_budget "$slug" "$final"', (ID_ROOT / compact).read_text())
        missing = []
        for script in sorted((ID_ROOT / "apps").glob("*/web/build.sh")):
            text = script.read_text()
            if compact in text:
                app = script.parent.parent.name
                self.assertTrue(text.rstrip().endswith(f"exec bash ../../../{compact} {app}"), app)
            elif "build-midway.sh" not in text and "wasm_size_budget" not in text:
                missing.append(script.parent.parent.name)
        self.assertEqual(missing, [])


if __name__ == "__main__":
    unittest.main()
