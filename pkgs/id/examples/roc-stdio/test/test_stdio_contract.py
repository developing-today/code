#!/usr/bin/env python3
"""Tests for stdio-contract.py on stand-in shell binaries (#23089)."""

import importlib.util
import io
import contextlib
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("stdio_contract", HERE / "stdio-contract.py")
contract = importlib.util.module_from_spec(spec)
spec.loader.exec_module(contract)

GOOD = """#!/usr/bin/env bash
echo "first screen"
while IFS= read -r line; do echo "got $line"; [[ $line == quit ]] && exit 0; done
exit 0
"""
NOISY_HANG = """#!/usr/bin/env bash
echo screen; sleep 30
"""
ESCAPES = """#!/usr/bin/env bash
printf 'screen \\033[2J\\n'; cat >/dev/null; exit 0
"""
RANDOM_OUT = """#!/usr/bin/env bash
echo "seed $RANDOM$RANDOM$RANDOM"; cat >/dev/null; exit 0
"""
SILENT = """#!/usr/bin/env bash
cat >/dev/null; exit 0
"""
CRASH = """#!/usr/bin/env bash
echo screen; echo boom >&2; exit 3
"""


class StdioContractTest(unittest.TestCase):
    def make_apps(self, root: Path, apps: dict) -> Path:
        for name, script in apps.items():
            folder = root / name / "stdio"
            folder.mkdir(parents=True)
            (folder / "main.roc").write_text("app [program] {}\n")
            if script is not None:
                binary = folder / f"{name}-stdio"
                binary.write_text(script)
                binary.chmod(0o755)
        return root

    def run_contract(self, root: Path, *extra):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
            code = contract.main(["--apps-dir", str(root), "--timeout", "3", *extra])
        return code, out.getvalue()

    def test_good_binary_passes_and_unbuilt_is_counted(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.make_apps(Path(tmp), {"alpha": GOOD, "beta": None})
            code, out = self.run_contract(root)
            self.assertEqual(code, 0, out)
            self.assertIn("ok   alpha", out)
            self.assertIn("1 passed, 0 failed, 1 without a built binary", out)

    def test_each_broken_binary_fails_with_its_reason(self):
        cases = {
            "hang": (NOISY_HANG, "no exit within"),
            "esc": (ESCAPES, "ESC byte"),
            "rand": (RANDOM_OUT, "different output"),
            "silent": (SILENT, "drew nothing"),
            "crash": (CRASH, "exit status 3"),
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = self.make_apps(Path(tmp), {name: script for name, (script, _) in cases.items()})
            code, out = self.run_contract(root)
            self.assertEqual(code, 1, out)
            for name, (_, reason) in cases.items():
                line = next((l for l in out.splitlines() if l.startswith(f"FAIL {name}:")), "")
                self.assertIn(reason, line, out)
            self.assertIn("0 passed, 5 failed", out)

    def test_shards_partition_the_sorted_apps(self):
        names = ["b", "a", "c", "e", "d"]
        with tempfile.TemporaryDirectory() as tmp:
            root = self.make_apps(Path(tmp), {n: GOOD for n in names})
            seen = []
            for k in range(2):
                _, out = self.run_contract(root, "--shard", f"{k}/2")
                seen.append([l.split()[1] for l in out.splitlines() if l.startswith("ok")])
            self.assertEqual(seen, [["a", "c", "e"], ["b", "d"]])

    def test_bad_arguments_are_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.make_apps(Path(tmp), {"alpha": GOOD})
            code, _ = self.run_contract(root, "nope")
            self.assertEqual(code, 2)
            with self.assertRaises(SystemExit):
                with contextlib.redirect_stderr(io.StringIO()):
                    contract.main(["--apps-dir", str(root), "--shard", "2/2"])


if __name__ == "__main__":
    unittest.main()
