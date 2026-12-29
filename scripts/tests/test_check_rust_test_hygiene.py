#!/usr/bin/env python3
"""Tests for check_rust_test_hygiene.py (#27160)."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "check_rust_test_hygiene.py"


def run_on(files: dict[str, str]):
    tmp = tempfile.TemporaryDirectory(prefix="rust-hygiene-")
    root = Path(tmp.name)
    for name, body in files.items():
        p = root / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(body)
    proc = subprocess.run(
        [sys.executable, str(SCRIPT), str(root)],
        text=True,
        capture_output=True,
        check=False,
    )
    tmp.cleanup()
    return proc


class HygieneTest(unittest.TestCase):
    def test_bare_should_panic_fails(self):
        proc = run_on({"a.rs": "#[test]\n#[should_panic]\nfn t() {}\n"})
        self.assertEqual(proc.returncode, 1, proc.stdout)
        self.assertIn("a.rs:2: bare #[should_panic]", proc.stdout)

    def test_bare_ignore_fails(self):
        proc = run_on({"a.rs": "#[test]\n#[ignore]\nfn t() {}\n"})
        self.assertEqual(proc.returncode, 1, proc.stdout)
        self.assertIn("bare #[ignore]", proc.stdout)

    def test_compliant_forms_pass(self):
        proc = run_on(
            {
                "a.rs": '#[should_panic(expected = "boom")]\nfn t() {}\n'
                '#[ignore = "needs network, #1"]\nfn u() {}\n'
            }
        )
        self.assertEqual(proc.returncode, 0, proc.stdout)
        self.assertIn("0 violations", proc.stdout)

    def test_mentions_in_comments_and_strings_pass(self):
        proc = run_on(
            {
                "a.rs": "//! it is `#[ignore]`d in CI\n"
                "// #[should_panic]\n"
                "/* #[ignore] */\n"
                'const S: &str = "#[should_panic]";\n'
            }
        )
        self.assertEqual(proc.returncode, 0, proc.stdout)

    def test_spaced_bare_form_fails(self):
        proc = run_on({"sub/b.rs": "#[ ignore ]\nfn t() {}\n"})
        self.assertEqual(proc.returncode, 1, proc.stdout)
        self.assertIn("b.rs:1", proc.stdout)


if __name__ == "__main__":
    unittest.main()
