#!/usr/bin/env python3
"""Regression tests for bin/openchamber-start.sh: argument handling
(issue #10547) and the conflict-marker guard for the live OpenCode
config (issue #16770, incident #16546)."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "bin" / "openchamber-start.sh"


def run(*args, state_path=None):
    env = dict(os.environ)
    if state_path is not None:
        env["OPENCHAMBER_OPENCODE_STATE"] = str(state_path)
    return subprocess.run(
        ["bash", str(SCRIPT), *args],
        text=True,
        capture_output=True,
        env=env,
    )


class OpenchamberStartArgContractTests(unittest.TestCase):
    def test_missing_argument_rejected(self):
        r = run()
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(r.returncode, 2)
        self.assertIn("usage:", r.stderr)

    def test_extra_argument_rejected(self):
        with tempfile.NamedTemporaryFile("w", suffix=".sh", delete=False) as f:
            f.write("#!/bin/sh\nexit 0\n")
            path = f.name
        os.chmod(path, 0o755)
        try:
            r = run(path, "extra-bogus-arg")
            self.assertNotEqual(r.returncode, 0)
            self.assertEqual(r.returncode, 2)
            self.assertIn("usage:", r.stderr)
            self.assertIn("unexpected argument", r.stderr)
        finally:
            os.unlink(path)

    def test_valid_single_argument_preserves_behavior(self):
        with tempfile.NamedTemporaryFile("w", suffix=".sh", delete=False) as f:
            f.write("#!/bin/sh\nexit 0\n")
            path = f.name
        os.chmod(path, 0o755)
        # The wrapper requires the standing server's state file
        # (openchamber#766); point it at a fixture via the
        # OPENCHAMBER_OPENCODE_STATE override so the valid-argument
        # contract is exercised without a live laptop state file.
        with tempfile.NamedTemporaryFile(
            "w", suffix=".json", delete=False
        ) as sf:
            sf.write('{"password": "fixture-password"}\n')
            state_path = sf.name
        try:
            r = run(path, state_path=state_path)
            # Valid invocation execs the serve script (exit 0) without usage error.
            self.assertEqual(r.returncode, 0)
            self.assertNotIn("usage:", r.stderr)
        finally:
            os.unlink(path)
            os.unlink(state_path)


def run_with_config(*args, config_path):
    env = dict(os.environ)
    env["OPENCHAMBER_OPENCODE_CONFIG"] = str(config_path)
    return subprocess.run(
        ["bash", str(SCRIPT), *args],
        text=True,
        capture_output=True,
        env=env,
    )


def dummy_serve_script(directory):
    path = Path(directory) / "serve.sh"
    path.write_text("#!/bin/sh\nexit 0\n")
    path.chmod(0o755)
    return str(path)


class OpenchamberStartMarkerGuardTests(unittest.TestCase):
    """Oracle: the #16546 incident — a live opencode.jsonc carrying
    unresolved conflict markers must stop the start, naming the file;
    a clean or absent config must not trip the guard (whatever later
    checks decide is a separate, pre-existing contract)."""

    def test_marked_config_refused_and_named(self):
        with tempfile.TemporaryDirectory() as d:
            config = Path(d) / "opencode.jsonc"
            config.write_text(
                '{\n  "plugin": [\n<<<<<<< HEAD\n    "a"\n=======\n    "b"\n>>>>>>> stash\n  ]\n}\n'
            )
            r = run_with_config(dummy_serve_script(d), config_path=config)
            self.assertEqual(r.returncode, 1)
            self.assertIn("conflict markers", r.stderr)
            self.assertIn(str(config), r.stderr)

    def test_bare_separator_line_refused(self):
        with tempfile.TemporaryDirectory() as d:
            config = Path(d) / "opencode.jsonc"
            config.write_text('{\n  "plugin": []\n}\n=======\n')
            r = run_with_config(dummy_serve_script(d), config_path=config)
            self.assertEqual(r.returncode, 1)
            self.assertIn("conflict markers", r.stderr)

    def test_clean_config_passes_guard(self):
        with tempfile.TemporaryDirectory() as d:
            config = Path(d) / "opencode.jsonc"
            config.write_text('{\n  "plugin": ["opencode-route"],\n  "model": "x"\n}\n')
            r = run_with_config(dummy_serve_script(d), config_path=config)
            self.assertNotIn("conflict markers", r.stderr)

    def test_absent_config_passes_guard(self):
        with tempfile.TemporaryDirectory() as d:
            config = Path(d) / "does-not-exist.jsonc"
            r = run_with_config(dummy_serve_script(d), config_path=config)
            self.assertNotIn("conflict markers", r.stderr)


if __name__ == "__main__":
    unittest.main()
