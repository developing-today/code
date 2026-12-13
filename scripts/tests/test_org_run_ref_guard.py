#!/usr/bin/env python3
"""Tests for scripts/org-run-ref-guard.sh (developing-today/code#23288).

The org-run setup guard used to reject every 7-39-char hex ref as an
abbreviated commit SHA. The guard now resolves hex-looking refs against
their repo: a hex ref that names a branch or a tag passes, and only an
unresolvable one is reported. These tests drive the guard with a fake
`git` on PATH that answers ls-remote from fixture files, so no network
or real repo state is needed.

Run: python3 scripts/tests/test_org_run_ref_guard.py -v
"""

import json
import os
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
GUARD = HERE.parent / "org-run-ref-guard.sh"
CODE = "developing-today/code"
OPENCODE = "developing-today-forks/opencode"

FAKE_GIT = textwrap.dedent("""\
    #!/usr/bin/env bash
    # Fake `git` for org-run-ref-guard tests: answers ls-remote from
    # fixture files under $GUARD_FIXTURE_DIR, one file per known ref:
    #   <repo with / as __>__<heads|tags>__<name>
    # Every ls-remote pattern is recorded in $GUARD_CALLS.
    set -euo pipefail
    if [ "${1:-}" != "ls-remote" ]; then
      echo "fake git: unexpected args: $*" >&2
      exit 99
    fi
    if [ "${GUARD_LS_REMOTE_FAIL:-0}" = "1" ]; then
      echo "fake git: ls-remote failed (fixture)" >&2
      exit 1
    fi
    url="$2"
    repo="${url#https://github.com/}"
    repo="${repo%.git}"
    shift 2
    for pattern in "$@"; do
      rest="${pattern#refs/}"
      type="${rest%%/*}"
      name="${rest#*/}"
      echo "${repo} ${pattern}" >> "$GUARD_CALLS"
      fixture="$GUARD_FIXTURE_DIR/${repo//\\//__}__${type}__${name}"
      if [ -f "$fixture" ]; then
        echo "0123456789abcdef0123456789abcdef01234567	${pattern}"
      fi
    done
    """)


def single(repo, ref):
    return [{"mode": "single", "repo": repo, "ref": ref, "command": "true"}]


def together(items):
    return [
        {
            "mode": "together",
            "repo": "code+opencode",
            "ref": "",
            "command": "true",
            "checkouts": [{"repo": r, "ref": f} for r, f in items],
        }
    ]


class RefGuardTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.fixture_dir = self.root / "fixtures"
        self.fixture_dir.mkdir()
        self.calls = self.root / "calls.txt"
        self.calls.write_text("")
        fake_git = self.bin / "git"
        fake_git.write_text(FAKE_GIT)
        fake_git.chmod(0o755)
        self.env = dict(os.environ)
        self.env["PATH"] = f"{self.bin}:{os.environ['PATH']}"
        self.env["GUARD_FIXTURE_DIR"] = str(self.fixture_dir)
        self.env["GUARD_CALLS"] = str(self.calls)

    def tearDown(self):
        self.tmp.cleanup()

    def add_ref(self, repo, kind, name):
        key = repo.replace("/", "__")
        (self.fixture_dir / f"{key}__{kind}__{name}").write_text("")

    def run_guard(self, matrix, fail_ls_remote=False):
        return self.run_guard_raw(json.dumps(matrix), fail_ls_remote)

    def run_guard_raw(self, raw, fail_ls_remote=False, args=()):
        env = dict(self.env)
        if fail_ls_remote:
            env["GUARD_LS_REMOTE_FAIL"] = "1"
        proc = subprocess.run(
            ["bash", str(GUARD), *args],
            input=raw,
            text=True,
            capture_output=True,
            env=env,
            timeout=30,
        )
        return proc

    def call_lines(self):
        return [line for line in self.calls.read_text().splitlines() if line]

    def test_hex_branch_exists_passes(self):
        self.add_ref(CODE, "heads", "deadbeef")
        proc = self.run_guard(single(CODE, "deadbeef"))
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), "")
        self.assertTrue(self.call_lines())

    def test_hex_tag_exists_passes(self):
        self.add_ref(CODE, "tags", "deadbeef")
        proc = self.run_guard(single(CODE, "deadbeef"))
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), "")

    def test_hex_unresolvable_is_reported(self):
        proc = self.run_guard(single(CODE, "abc1234"))
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), "developing-today/code@abc1234")

    def test_full_sha_passes_without_lookup(self):
        proc = self.run_guard(single(CODE, "0123456789abcdef0123456789abcdef01234567"))
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), "")
        self.assertEqual(self.call_lines(), [])

    def test_non_hex_ref_passes_without_lookup(self):
        proc = self.run_guard(single(CODE, "main"))
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), "")
        self.assertEqual(self.call_lines(), [])

    def test_empty_ref_passes_without_lookup(self):
        proc = self.run_guard(single(CODE, ""))
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), "")
        self.assertEqual(self.call_lines(), [])

    def test_together_reports_only_unresolvable(self):
        self.add_ref(CODE, "heads", "deadbeef")
        proc = self.run_guard(together([(CODE, "deadbeef"), (OPENCODE, "badc0de")]))
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), "developing-today-forks/opencode@badc0de")

    def test_duplicate_hex_ref_reported_once(self):
        matrix = single(CODE, "abc1234") + single(CODE, "abc1234")
        proc = self.run_guard(matrix)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), "developing-today/code@abc1234")

    def test_multiple_bad_refs_joined_with_comma_space(self):
        matrix = single(CODE, "abc1234") + single(OPENCODE, "badc0de")
        proc = self.run_guard(matrix)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(
            sorted(proc.stdout.strip().split(", ")),
            sorted(
                [
                    "developing-today/code@abc1234",
                    "developing-today-forks/opencode@badc0de",
                ]
            ),
        )

    def test_misshapen_matrix_exits_2_without_lookup(self):
        # #23697: a matrix the guard cannot read must never be
        # certified as "no bad refs", and no ls-remote may run for it
        # (an empty repo used to collapse in the tab-separated
        # intermediate and look up a repo named after the ref).
        cases = [
            "",
            "{}",
            "[]",
            "not json",
            "[] []",
            json.dumps([{"mode": "bogus", "repo": CODE, "ref": "main"}]),
            json.dumps([{"mode": "single", "repo": "", "ref": "abcdef1"}]),
            json.dumps([{"mode": "single", "ref": "abcdef1"}]),
            json.dumps([{"mode": "single", "repo": "a/b\tc", "ref": "abcdef1"}]),
            json.dumps([{"mode": "single", "repo": CODE, "ref": 123}]),
            json.dumps([{"mode": "together", "checkouts": None}]),
            json.dumps([{"mode": "together", "checkouts": []}]),
            json.dumps([{"mode": "together", "checkouts": [{"repo": CODE}]}]),
            json.dumps(["not-a-leg"]),
        ]
        for raw in cases:
            with self.subTest(raw=raw):
                proc = self.run_guard_raw(raw)
                self.assertEqual(proc.returncode, 2, proc.stdout)
                self.assertIn("org-run-ref-guard:", proc.stderr)
                self.assertEqual(proc.stdout.strip(), "")
        self.assertEqual(self.call_lines(), [])

    def test_duplicate_keys_and_control_chars_exit_2_without_lookup(self):
        # #23873: duplicate JSON keys used to collapse last-wins in jq
        # before validation (an abbreviated-SHA ref overwritten by
        # "main" passed silently), and a newline-bearing repo split the
        # tab-separated intermediate so ls-remote ran against a repo
        # named after the ref. Both are misshapen: exit 2, no lookup.
        cases = [
            '[{"mode":"single","repo":"developing-today/code",'
            '"ref":"deadbee","ref":"main"}]',
            '[{"mode":"together","mode":"single",'
            '"repo":"developing-today/code","ref":"main"}]',
            '[{"mode":"together","checkouts":'
            '[{"repo":"developing-today/code","ref":"deadbee",'
            '"ref":"main"}]}]',
            json.dumps(
                [
                    {
                        "mode": "single",
                        "repo": "developing-today/code\n",
                        "ref": "deadbee",
                    }
                ]
            ),
            json.dumps([{"mode": "single", "repo": CODE, "ref": "deadbee\n"}]),
            json.dumps([{"mode": "single", "repo": CODE, "ref": "deadbee\r"}]),
            json.dumps([{"mode": "single", "repo": CODE, "ref": "main branch"}]),
        ]
        for raw in cases:
            with self.subTest(raw=raw):
                proc = self.run_guard_raw(raw)
                self.assertEqual(proc.returncode, 2, proc.stdout)
                self.assertIn("org-run-ref-guard:", proc.stderr)
                self.assertEqual(proc.stdout.strip(), "")
        self.assertEqual(self.call_lines(), [])

    def test_extra_argument_exits_2(self):
        proc = self.run_guard_raw(json.dumps(single(CODE, "main")), args=("extra",))
        self.assertEqual(proc.returncode, 2)
        self.assertIn("unexpected argument", proc.stderr)
        self.assertEqual(self.call_lines(), [])

    def test_ls_remote_failure_exits_2(self):
        proc = self.run_guard(single(CODE, "deadbeef"), fail_ls_remote=True)
        self.assertEqual(proc.returncode, 2)
        self.assertIn("ls-remote failed", proc.stderr)

    def test_newline_argument_cannot_forge_log_lines(self):
        # #24206: unexpected arguments are %q-quoted; a
        # newline-bearing argument must not forge ::error::
        # workflow-command lines.
        proc = self.run_guard_raw(
            json.dumps(single(CODE, "main")), args=("x\n::error::forged\nPASS: forged",)
        )
        self.assertEqual(proc.returncode, 2)
        self.assertIn("unexpected argument", proc.stderr)
        for line in (proc.stdout + proc.stderr).splitlines():
            self.assertFalse(line.startswith("::error::"), line)
            self.assertFalse(line.startswith("PASS:"), line)
        self.assertEqual(self.call_lines(), [])


if __name__ == "__main__":
    unittest.main()
