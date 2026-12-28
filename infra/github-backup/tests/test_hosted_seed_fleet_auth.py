#!/usr/bin/env python3
"""Tests for F11 authenticated source fetch and PR refs in hosted_seed_fleet.py.

Oracles:
- Optional token env vars are injected exclusively via GIT_CONFIG_COUNT/KEY/VALUE
  HTTP Authorization headers (never in clone URL, argv, stderr, or .git/config).
- Missing token falls back safely to unauthenticated HTTPS without auth headers.
- --include-pull-refs fetches refs/pull/*/head when present and succeeds when absent.
- Strict CLI (#3352) rejects invalid --token-env names and invalid --repo names
  with exit code 2 before creating root or running git.

Run: python3 infra/github-backup/tests/test_hosted_seed_fleet_auth.py
"""

import base64
import json
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr
from io import StringIO
from unittest.mock import patch

BIN = os.path.abspath(
    os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "bin")
)
sys.path.insert(0, BIN)

import hosted_seed_fleet


def git(*args, cwd=None):
    return subprocess.run(
        ["git", *args], cwd=cwd, capture_output=True, text=True, check=True
    )


class HostedSeedFleetAuthTests(unittest.TestCase):
    def test_auth_header_env_only_and_never_leaks(self):
        # Oracle: token is base64-encoded into GIT_CONFIG_VALUE_0 only; raw token
        # and encoded value are redacted from any raised RuntimeError message.
        secret = "ghs_SUPERSECRET_TOKEN_VALUE_12345"
        expected_b64 = base64.b64encode(
            f"x-access-token:{secret}".encode("utf-8")
        ).decode("ascii")
        env, redact = hosted_seed_fleet._build_git_auth_env(
            {"GITHUB_SOURCE_TOKEN": secret}
        )
        self.assertEqual(env["GIT_CONFIG_COUNT"], "1")
        self.assertEqual(
            env["GIT_CONFIG_KEY_0"], "http.https://github.com/.extraheader"
        )
        self.assertEqual(
            env["GIT_CONFIG_VALUE_0"], f"AUTHORIZATION: basic {expected_b64}"
        )
        self.assertEqual(env["GIT_TERMINAL_PROMPT"], "0")
        self.assertIn(secret, redact)
        self.assertIn(expected_b64, redact)

        # Unauthenticated fallback: no GIT_CONFIG_* auth headers added.
        env_no_auth, redact_empty = hosted_seed_fleet._build_git_auth_env({})
        self.assertNotIn("GIT_CONFIG_COUNT", env_no_auth)
        self.assertEqual(redact_empty, ())

        # Simulated git failure echoing both secret and base64 must be redacted.
        fake_proc = subprocess.CompletedProcess(
            args=["git"],
            returncode=128,
            stdout="",
            stderr=f"fatal: auth failed for {secret} / {expected_b64}",
        )
        with (
            patch.dict(os.environ, {"GITHUB_SOURCE_TOKEN": secret}, clear=True),
            patch.object(
                hosted_seed_fleet.subprocess, "run", return_value=fake_proc
            ) as run_mock,
        ):
            with self.assertRaises(RuntimeError) as ctx:
                hosted_seed_fleet._git(
                    ["clone", "--mirror", "--", "https://github.com/o/r.git", "/tmp/x"]
                )
        err_msg = str(ctx.exception)
        self.assertNotIn(secret, err_msg)
        self.assertNotIn(expected_b64, err_msg)
        self.assertIn("[REDACTED]", err_msg)
        called_argv = run_mock.call_args.args[0]
        self.assertNotIn(secret, " ".join(called_argv))
        self.assertNotIn(expected_b64, " ".join(called_argv))

    def test_custom_token_env_and_fallback_when_unset(self):
        # Oracle: --token-env selects the named variable strictly; unset var
        # falls back to unauthenticated rather than reading GH_TOKEN.
        env, _ = hosted_seed_fleet._build_git_auth_env(
            {"GH_TOKEN": "should_not_be_used"}, token_env="CUSTOM_SOURCE_TOKEN"
        )
        self.assertNotIn("GIT_CONFIG_COUNT", env)

        env2, _ = hosted_seed_fleet._build_git_auth_env(
            {"CUSTOM_SOURCE_TOKEN": "tok_custom"}, token_env="CUSTOM_SOURCE_TOKEN"
        )
        self.assertEqual(env2["GIT_CONFIG_COUNT"], "1")

    def test_include_pull_refs_with_real_temp_repo_no_token_in_config(self):
        # Oracle: real bare clone via local mirror fetches refs/pull/3/head when
        # present, succeeds cleanly when absent, and writes no secret to config.
        with tempfile.TemporaryDirectory() as tmp:
            src = os.path.join(tmp, "src")
            os.makedirs(src)
            git("init", "-b", "main", cwd=src)
            git("config", "user.email", "t@example.invalid", cwd=src)
            git("config", "user.name", "t", cwd=src)
            with open(os.path.join(src, "f.txt"), "w", encoding="utf-8") as fh:
                fh.write("hello\n")
            git("add", "f.txt", cwd=src)
            git("commit", "-m", "one", cwd=src)
            git("checkout", "-b", "pr3", cwd=src)
            with open(os.path.join(src, "pr.txt"), "w", encoding="utf-8") as fh:
                fh.write("pr\n")
            git("add", "pr.txt", cwd=src)
            git("commit", "-m", "pr3", cwd=src)
            pr_oid = git("rev-parse", "HEAD", cwd=src).stdout.strip()
            git("checkout", "main", cwd=src)
            git("branch", "-D", "pr3", cwd=src)
            origin = os.path.join(tmp, "origin.git")
            git("clone", "--mirror", src, origin)
            git("--git-dir", origin, "fetch", src, f"{pr_oid}:refs/pull/3/head")

            root = os.path.join(tmp, "out")
            secret = "ghs_DO_NOT_WRITE_TO_DISK"
            real_git = hosted_seed_fleet._git

            def local_git(args, *, token_env=None, return_stdout=False):
                mapped = [
                    origin if a == "https://github.com/owner/repo.git" else a
                    for a in args
                ]
                return real_git(
                    mapped, token_env=token_env, return_stdout=return_stdout
                )

            with (
                patch.dict(os.environ, {"GITHUB_SOURCE_TOKEN": secret}, clear=True),
                patch.object(hosted_seed_fleet, "_git", side_effect=local_git),
            ):
                rc = hosted_seed_fleet.run_all(
                    root, repos=["owner/repo"], include_pull_refs=True
                )
            self.assertEqual(rc, 0)
            dest = os.path.join(root, "owner/repo.git")
            got_pr = git(
                "--git-dir", dest, "rev-parse", "refs/pull/3/head"
            ).stdout.strip()
            self.assertEqual(got_pr, pr_oid)
            with open(os.path.join(dest, "config"), encoding="utf-8") as fh:
                config_text = fh.read()
            self.assertNotIn(secret, config_text)
            with open(os.path.join(root, "plan.json"), encoding="utf-8") as fh:
                self.assertEqual(json.load(fh), [{"repo": "owner/repo"}])

    def test_include_pull_refs_skips_fetch_when_upstream_has_no_prs(self):
        # Oracle: ls-remote returning empty skips fetch so zero-PR repos pass.
        calls = []

        def fake_git(args, *, token_env=None, return_stdout=False):
            calls.append(args)
            if args[0] == "ls-remote":
                return ""
            return None

        with patch.object(hosted_seed_fleet, "_git", side_effect=fake_git):
            hosted_seed_fleet._fetch_pull_refs("/tmp/dest", "owner/repo")
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0][0], "ls-remote")

    def test_strict_cli_rejects_bad_repo_and_token_env(self):
        # Oracle (#3352): invalid --repo or --token-env exits 2 before root
        # creation or git execution.
        with tempfile.TemporaryDirectory() as parent:
            root = os.path.join(parent, "never-created")
            with patch.object(hosted_seed_fleet, "_git") as git_mock:
                with redirect_stderr(StringIO()):
                    self.assertEqual(
                        hosted_seed_fleet.main(
                            ["--root", root, "--repo", "bad/../../x"]
                        ),
                        2,
                    )
                    self.assertEqual(
                        hosted_seed_fleet.main(
                            ["--root", root, "--token-env", "bad-var"]
                        ),
                        2,
                    )
                    self.assertEqual(
                        hosted_seed_fleet.main(
                            ["--root", root, "--token-env", "ghs_secret"]
                        ),
                        2,
                    )
                self.assertFalse(os.path.exists(root))
                git_mock.assert_not_called()

    def test_non_numeric_git_config_count_raises_instead_of_overwriting(self):
        # Oracle: invalid GIT_CONFIG_COUNT fails loudly rather than resetting to 0
        # and clobbering GIT_CONFIG_KEY_0.
        for bad in ("abc", "-1", "1.5", " 1"):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    hosted_seed_fleet._build_git_auth_env(
                        {
                            "GITHUB_SOURCE_TOKEN": "tok",
                            "GIT_CONFIG_COUNT": bad,
                            "GIT_CONFIG_KEY_0": "existing.key",
                            "GIT_CONFIG_VALUE_0": "existing.val",
                        }
                    )


if __name__ == "__main__":
    unittest.main()
