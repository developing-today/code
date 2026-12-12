#!/usr/bin/env python3
"""Argument-contract regressions for pkgs/mcpx/scripts/openapi-sdk-check.sh.

The script declares a zero-argument command line (#3352), so an extra
positional or an unknown flag must be a usage error (exit 2) before any
side effect: no temp dir, no subprocess, no network. Each case runs the
real script with fake `mktemp`/`go`/`python3` on PATH that record any
invocation, and a private empty TMPDIR, so the oracle is what the
script actually did — not what it claims.

Run: python3 -m unittest discover -s pkgs/mcpx/scripts/tests -p 'test_openapi_sdk_check_args.py' -v
"""

import os
import subprocess
import tempfile
import unittest

REPO_MCPX = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SCRIPT = os.path.join(REPO_MCPX, "scripts", "openapi-sdk-check.sh")

FAKE_TOOL = """#!/usr/bin/env bash
echo "$0 $*" >> "$INVOCATIONS_LOG"
exit 99
"""


class OpenApiSdkCheckArgsTest(unittest.TestCase):
    def run_script(self, args):
        """Run the real script with fakes on PATH; return (proc, invocations, tmpdir)."""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        fake_bin = os.path.join(tmp.name, "bin")
        os.makedirs(fake_bin)
        invocations = os.path.join(tmp.name, "invocations.log")
        env = dict(os.environ)
        env["INVOCATIONS_LOG"] = invocations
        env["TMPDIR"] = os.path.join(tmp.name, "tmp")
        os.makedirs(env["TMPDIR"])
        for tool in ("mktemp", "go", "python3"):
            path = os.path.join(fake_bin, tool)
            with open(path, "w") as handle:
                handle.write(FAKE_TOOL)
            os.chmod(path, 0o755)
        env["PATH"] = fake_bin + os.pathsep + env["PATH"]
        proc = subprocess.run(
            ["bash", SCRIPT, *args],
            capture_output=True,
            text=True,
            env=env,
            timeout=60,
        )
        called = []
        if os.path.exists(invocations):
            with open(invocations) as handle:
                called = [line.strip() for line in handle if line.strip()]
        return proc, called, os.listdir(env["TMPDIR"])

    def test_unexpected_arguments_fail_before_side_effects(self):
        # #23275: an extra positional, an unknown flag, and --help (no
        # --help is defined, so it is an unknown flag too) are all the
        # same event: a usage error naming the offending argument.
        for args in (["stray"], ["--bogus"], ["--help"]):
            with self.subTest(args=args):
                proc, called, tmpdir_contents = self.run_script(args)
                self.assertEqual(proc.returncode, 2, proc.stderr)
                self.assertIn("Usage: scripts/openapi-sdk-check.sh", proc.stderr)
                self.assertIn(
                    f"unexpected argument: {args[0]}", proc.stderr
                )
                self.assertEqual(called, [], "a side-effect tool was invoked")
                self.assertEqual(
                    tmpdir_contents, [], "a temp dir was created"
                )


if __name__ == "__main__":
    unittest.main()
