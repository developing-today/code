"""CLI tests for the shared Wasm size budget boundaries."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from roc_wasm_budget import EXCLUSIVE_DEFAULT, WASM_V1, main


class Budget(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.artifact = self.root / "fixture.wasm"

    def fixture(self, size):
        # Header/size-only fixture; full Wasm validation is the build's job.
        self.artifact.write_bytes(WASM_V1 + bytes(size - len(WASM_V1)))

    def invoke(self, *options, artifact=None, app="fixture/web"):
        out, err = StringIO(), StringIO()
        target = self.artifact if artifact is None else artifact
        with redirect_stdout(out), redirect_stderr(err):
            try:
                code = main([str(target), "--app", app, *options])
            except SystemExit as error:
                code = error.code
        return code, out.getvalue(), err.getvalue()

    def test_just_under_default_passes(self):
        self.fixture(EXCLUSIVE_DEFAULT - 1)
        code, out, err = self.invoke()
        self.assertEqual((code, err), (0, ""))
        self.assertIn("'fixture/web': 399999 bytes; must be below 400000 bytes", out)

    def test_equal_and_over_default_fail_with_actual_size(self):
        for size in (EXCLUSIVE_DEFAULT, EXCLUSIVE_DEFAULT + 1):
            with self.subTest(size=size):
                self.fixture(size)
                code, out, err = self.invoke()
                self.assertEqual((code, out), (1, ""))
                self.assertIn(f"{size} bytes; must be below {EXCLUSIVE_DEFAULT} bytes", err)

    def test_stricter_ceiling_requires_no_override_reason(self):
        self.fixture(24)
        self.assertEqual(self.invoke("--limit-bytes", "25")[0], 0)
        self.assertEqual(self.invoke("--limit-bytes", "24")[0], 1)

    def test_higher_ceiling_requires_explicit_reason(self):
        self.fixture(EXCLUSIVE_DEFAULT)
        code, _, err = self.invoke("--limit-bytes", "410000", "--override-reason", "  ")
        self.assertEqual(code, 2)
        self.assertIn("requires a nonempty --override-reason", err)
        code, out, _ = self.invoke("--limit-bytes", "410000", "--override-reason", "measured assets")
        self.assertEqual(code, 0)
        self.assertIn("override: 'measured assets'", out)

    def test_non_wasm_missing_and_symlink_are_errors(self):
        self.assertEqual(self.invoke()[0], 2)
        self.artifact.write_bytes(b"not wasm")
        self.assertIn("not a core Wasm v1 artifact", self.invoke()[2])
        self.fixture(24)
        link = self.root / "link.wasm"
        link.symlink_to(self.artifact)
        self.assertEqual(self.invoke(artifact=link)[0], 2)

    def test_blank_app_and_malformed_limit_are_usage_errors(self):
        self.fixture(24)
        self.assertEqual(self.invoke(app="   ")[0], 2)
        self.assertEqual(self.invoke(artifact="")[0], 2)
        self.assertEqual(self.invoke("--limit-bytes", "100", "--override-reason", "")[0], 2)
        self.assertEqual(self.invoke("--limit-bytes", "100", "--override-reason", "   ")[0], 2)
        for bad in ("0", "-2", "999999999999999999999999", "1e6", "24.5"):
            with self.subTest(bad=bad):
                self.assertEqual(self.invoke("--limit-bytes", bad)[0], 2)


    def test_json_output_reports_headroom_and_override_reason(self):
        import json

        self.fixture(EXCLUSIVE_DEFAULT - 10)
        code, out, err = self.invoke("--json")
        self.assertEqual((code, err), (0, ""))
        data = json.loads(out)
        self.assertEqual(data["app"], "fixture/web")
        self.assertEqual(data["size_bytes"], EXCLUSIVE_DEFAULT - 10)
        self.assertEqual(data["limit_bytes"], EXCLUSIVE_DEFAULT)
        self.assertEqual(data["headroom_bytes"], 9)
        self.assertTrue(data["within_budget"])
        self.assertNotIn("override_reason", data)

        self.fixture(EXCLUSIVE_DEFAULT)
        code, out, err = self.invoke("--json")
        self.assertEqual((code, out), (1, ""))
        over = json.loads(err)
        self.assertEqual(over["headroom_bytes"], -1)
        self.assertFalse(over["within_budget"])

        code, out, err = self.invoke(
            "--json", "--limit-bytes", "410000", "--override-reason", "measured assets"
        )
        self.assertEqual((code, err), (0, ""))
        override_data = json.loads(out)
        self.assertEqual(override_data["override_reason"], "measured assets")
        self.assertEqual(override_data["headroom_bytes"], 9999)

    def test_limit_at_wasm_header_size_is_usage_error(self):
        self.fixture(24)
        self.assertEqual(self.invoke("--limit-bytes", str(len(WASM_V1)))[0], 2)

if __name__ == "__main__":
    unittest.main()
