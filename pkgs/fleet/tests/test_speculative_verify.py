#!/usr/bin/env python3
"""Tests for pkgs/fleet/speculative-verify.py (code#21057).

Oracle: the safety properties the design issue lists. A key change
(write, commit, toolchain, check set) makes a result absent. A tree that
moves during a run records nothing. A run over its budget is cancelled,
never green. The lane's index and working tree are left unchanged.
Results are never authoritative. The final gate reruns and ignores the
cache. A run is refused, not queued, when no slot is free.

Hermetic: each case builds its own throwaway git repo. No network.
"""

import contextlib
import importlib.util
import io
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(os.path.dirname(HERE), "speculative-verify.py")

_spec = importlib.util.spec_from_file_location("speculative_verify", SCRIPT)
sv = importlib.util.module_from_spec(_spec)
# Registered before it runs: dataclasses resolve string annotations
# through sys.modules[cls.__module__].
sys.modules["speculative_verify"] = sv
_spec.loader.exec_module(sv)


def git(repo, *args):
    return subprocess.run(
        ["git", "-C", repo, *args], check=True, capture_output=True, text=True
    ).stdout.strip()


class Repo:
    def __init__(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="spec-verify-test-")
        self.path = self._tmp.name
        git(self.path, "init", "-q", "-b", "main")
        git(self.path, "config", "user.email", "t@example.invalid")
        git(self.path, "config", "user.name", "t")
        git(self.path, "config", "commit.gpgsign", "false")
        self.write("a.txt", "one\n")
        with open(os.path.join(self.path, ".gitignore"), "w") as f:
            f.write("ignored/\n")
        git(self.path, "add", "-A")
        git(self.path, "commit", "-q", "-m", "init")

    def write(self, name, text):
        p = os.path.join(self.path, name)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)

    def cleanup(self):
        self._tmp.cleanup()


def call(*argv):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        code = sv.main(list(argv))
    text = out.getvalue().strip()
    return code, json.loads(text) if text else None


class SpeculativeVerifyTests(unittest.TestCase):
    def setUp(self):
        self.repo = Repo()
        self.addCleanup(self.repo.cleanup)
        self.base = ["--worktree", self.repo.path, "--check", "true"]

    def run_(self, *extra):
        return call("run", *self.base, *extra)

    def lookup(self, *extra):
        return call("lookup", *self.base, *extra)[1]

    def test_fresh_result_is_found_and_never_authoritative(self):
        code, rec = self.run_()
        self.assertEqual(code, 0)
        self.assertEqual(rec["verdict"], "likely green")
        self.assertIs(rec["authoritative"], False)
        got = self.lookup()
        self.assertEqual(got["verdict"], "likely green")
        self.assertIs(got["authoritative"], False)

    def test_a_failing_check_is_likely_red(self):
        code, rec = call("run", "--worktree", self.repo.path, "--check", "false")
        self.assertEqual(code, 0)
        self.assertEqual(rec["verdict"], "likely red")

    def test_uncommitted_write_invalidates(self):
        self.run_()
        self.repo.write("a.txt", "two\n")
        self.assertEqual(self.lookup()["verdict"], "absent")

    def test_untracked_file_invalidates(self):
        self.run_()
        self.repo.write("new.txt", "x\n")
        self.assertEqual(self.lookup()["verdict"], "absent")

    def test_ignored_file_does_not_invalidate(self):
        self.run_()
        self.repo.write("ignored/build.out", "x\n")
        self.assertEqual(self.lookup()["verdict"], "likely green")

    def test_a_subdirectory_worktree_still_hashes_the_whole_tree(self):
        self.repo.write("sub/x.txt", "x\n")
        git(self.repo.path, "add", "-A")
        git(self.repo.path, "commit", "-q", "-m", "sub")
        sub = os.path.join(self.repo.path, "sub")
        call("run", "--worktree", sub, "--check", "true")
        got = call("lookup", "--worktree", sub, "--check", "true")[1]
        self.assertEqual(got["verdict"], "likely green")
        # A change outside the subdirectory still moves the key.
        self.repo.write("a.txt", "changed\n")
        got = call("lookup", "--worktree", sub, "--check", "true")[1]
        self.assertEqual(got["verdict"], "absent")

    def test_new_commit_invalidates_even_with_the_same_tree(self):
        self.run_()
        git(self.repo.path, "commit", "-q", "--allow-empty", "-m", "empty")
        self.assertEqual(self.lookup()["verdict"], "absent")

    def test_toolchain_change_invalidates(self):
        self.repo.write("ignored/tc", "1.0\n")
        tc = ["--toolchain", "cat ignored/tc"]
        self.run_(*tc)
        self.assertEqual(self.lookup(*tc)["verdict"], "likely green")
        self.repo.write("ignored/tc", "1.1\n")
        self.assertEqual(self.lookup(*tc)["verdict"], "absent")

    def test_check_set_change_invalidates(self):
        self.run_()
        got = call(
            "lookup", "--worktree", self.repo.path, "--check", "true", "--check", "true"
        )[1]
        self.assertEqual(got["verdict"], "absent")

    def test_a_tree_that_moves_during_the_run_records_nothing(self):
        code, rec = call(
            "run", "--worktree", self.repo.path, "--check", "echo moved > a.txt"
        )
        self.assertEqual(code, 0)
        self.assertEqual(rec["verdict"], "discarded")
        # Neither the old nor the new tree has a record.
        got = call(
            "lookup", "--worktree", self.repo.path, "--check", "echo moved > a.txt"
        )[1]
        self.assertEqual(got["verdict"], "absent")

    def test_over_budget_is_cancelled_never_green(self):
        start = time.monotonic()
        code, rec = call(
            "run",
            "--worktree",
            self.repo.path,
            "--check",
            "sleep 30",
            "--check",
            "true",
            "--budget",
            "0.5",
        )
        self.assertLess(time.monotonic() - start, 10)
        self.assertEqual(code, 0)
        self.assertEqual(rec["verdict"], "cancelled")
        self.assertEqual(
            [r["status"] for r in rec["results"]], ["cancelled", "cancelled"]
        )

    def test_index_and_working_tree_are_left_alone(self):
        self.repo.write("staged.txt", "s\n")
        git(self.repo.path, "add", "staged.txt")
        self.repo.write("untracked.txt", "u\n")
        index = os.path.join(self.repo.path, ".git", "index")
        before_status = git(self.repo.path, "status", "--porcelain")
        with open(index, "rb") as f:
            before_index = f.read()
        self.run_()
        self.lookup()
        with open(index, "rb") as f:
            self.assertEqual(f.read(), before_index)
        self.assertEqual(git(self.repo.path, "status", "--porcelain"), before_status)

    def test_checks_see_the_speculative_marker(self):
        _, rec = call(
            "run",
            "--worktree",
            self.repo.path,
            "--check",
            'test "$FLEET_SPECULATIVE" = 1',
        )
        self.assertEqual(rec["verdict"], "likely green")

    def test_gate_reruns_and_ignores_a_green_record(self):
        # A green speculative record exists for this exact key...
        os.environ["SPEC_TEST_FLAG"] = "ok"
        self.addCleanup(os.environ.pop, "SPEC_TEST_FLAG", None)
        check = '[ "$SPEC_TEST_FLAG" = ok ]'
        _, rec = call("run", "--worktree", self.repo.path, "--check", check)
        self.assertEqual(rec["verdict"], "likely green")
        # ...but the gate reruns on the same tree and sees the real outcome.
        os.environ["SPEC_TEST_FLAG"] = "broken"
        code, gate = call("gate", "--worktree", self.repo.path, "--check", check)
        self.assertEqual(code, 1)
        self.assertEqual(gate["gate"], "fail")

    def test_no_free_slot_is_refused_not_queued(self):
        lock_dir = os.path.join(self.repo.path, ".git", "test-slots")
        with sv.slot(lock_dir, 1) as held:
            self.assertIsNotNone(held)
            code, rec = self.run_("--slots", "1", "--lock-dir", lock_dir)
        self.assertEqual(code, 3)
        self.assertEqual(rec["verdict"], "refused")
        # Released: the next run gets the slot.
        code, rec = self.run_("--slots", "1", "--lock-dir", lock_dir)
        self.assertEqual(code, 0)

    def test_abbreviated_options_fail_before_commands_or_filesystem_effects(self):
        with tempfile.TemporaryDirectory() as d:
            marker = os.path.join(d, "check-ran")
            lock_dir = os.path.join(d, "run-locks")
            for verb in ("run", "lookup", "gate"):
                with self.subTest(verb=verb):
                    args = [
                        sys.executable,
                        SCRIPT,
                        verb,
                        "--work",
                        self.repo.path,
                        "--check",
                        f"touch {marker}",
                    ]
                    if verb == "run":
                        args.extend(["--lock-dir", lock_dir])

                    proc = subprocess.run(args, capture_output=True, text=True)

                    self.assertEqual(proc.returncode, 2, proc.stderr)
                    self.assertFalse(os.path.exists(marker))
                    self.assertFalse(os.path.exists(lock_dir))
                    self.assertFalse(
                        os.path.exists(
                            os.path.join(self.repo.path, ".git", "fleet-speculative")
                        )
                    )

    def test_not_a_repo_is_a_usage_error(self):
        with tempfile.TemporaryDirectory() as d:
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                code, _ = call("lookup", "--worktree", d, "--check", "true")
        self.assertEqual(code, 2)

    def test_abbreviated_long_options_are_rejected(self):
        # #23296: argparse abbreviation is off on the root parser and every
        # subparser, so an unambiguous prefix of a declared long option is
        # a usage error (exit 2), never a silent alias.
        abbrevs = {
            "run": ["--work", "--chec", "--tool", "--bud", "--slot", "--lock"],
            "lookup": ["--work", "--chec", "--tool"],
            "gate": ["--work", "--chec", "--tool", "--bud"],
        }
        for verb, flags in abbrevs.items():
            for flag in flags:
                argv = [
                    verb,
                    flag,
                    "x",
                    "--worktree",
                    self.repo.path,
                    "--check",
                    "true",
                ]
                err = io.StringIO()
                with contextlib.redirect_stderr(err):
                    with self.assertRaises(SystemExit) as cm:
                        sv.parser().parse_args(argv)
                self.assertEqual(cm.exception.code, 2)
                self.assertIn("unrecognized arguments", err.getvalue())
        # The rejection happens before any check runs or any result/lock
        # file is created: no result directory exists after all rejections.
        result_dir = os.path.join(self.repo.path, ".git", sv.RESULT_DIR)
        self.assertFalse(os.path.exists(result_dir))
        # The full declared flags still parse for every verb.
        for verb in ("run", "lookup", "gate"):
            a = sv.parser().parse_args(
                [verb, "--worktree", self.repo.path, "--check", "true"]
            )
            self.assertEqual(a.verb, verb)
            self.assertEqual(a.worktree, self.repo.path)


if __name__ == "__main__":
    unittest.main(verbosity=2)
