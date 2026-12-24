#!/usr/bin/env python3
"""Contract tests for the worker preflight's origin/main shadow guard."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
PREFLIGHT = ROOT / "scripts" / "worker-preflight.sh"


class TestWorkerPreflight(unittest.TestCase):
    def test_rejects_unexpected_arguments_before_checks(self):
        with tempfile.TemporaryDirectory(prefix="worker-preflight-") as tmp:
            repo = Path(tmp)
            result = subprocess.run(
                ["bash", str(PREFLIGHT), "extra-arg"],
                cwd=repo,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(result.returncode, 2, result)
            self.assertIn("usage error", result.stderr)
            self.assertIn("unexpected argument", result.stderr)
            self.assertNotIn("worker-preflight: clean", result.stdout)

    def test_clean_repo_passes_and_local_origin_main_branch_fails(self):
        with tempfile.TemporaryDirectory(prefix="worker-preflight-") as tmp:
            repo = Path(tmp)
            env = os.environ.copy()
            env.update(
                GIT_AUTHOR_NAME="Worker preflight test",
                GIT_AUTHOR_EMAIL="worker-preflight@example.invalid",
                GIT_COMMITTER_NAME="Worker preflight test",
                GIT_COMMITTER_EMAIL="worker-preflight@example.invalid",
            )

            subprocess.run(["git", "init", "--quiet", str(repo)], check=True)
            config = repo / ".opencode" / "opencode.jsonc"
            config.parent.mkdir(parents=True)
            config.write_text('{"provider": {"test": {}}}\n')
            subprocess.run(
                ["git", "-C", str(repo), "add", ".opencode/opencode.jsonc"],
                check=True,
            )
            subprocess.run(
                [
                    "git",
                    "-C",
                    str(repo),
                    "-c",
                    "user.name=Worker preflight test",
                    "-c",
                    "user.email=worker-preflight@example.invalid",
                    "commit",
                    "--quiet",
                    "-m",
                    "fixture",
                ],
                check=True,
                env=env,
            )

            clean = subprocess.run(
                ["bash", str(PREFLIGHT)],
                cwd=repo,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(clean.returncode, 0, clean.stderr)
            self.assertIn("worker-preflight: clean", clean.stdout)

            head = subprocess.check_output(
                ["git", "-C", str(repo), "rev-parse", "HEAD"], text=True
            ).strip()
            subprocess.run(
                ["git", "-C", str(repo), "update-ref", "refs/heads/origin/main", head],
                check=True,
            )

            shadowed = subprocess.run(
                ["bash", str(PREFLIGHT)],
                cwd=repo,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(shadowed.returncode, 1)
            self.assertIn("refs/heads/origin/main", shadowed.stderr)
            self.assertIn("shadows refs/remotes/origin/main", shadowed.stderr)

    def _init_repo_with_config(self, repo, config_bytes):
        """Init a repo whose HEAD commits .opencode/opencode.jsonc of the given size."""
        env = os.environ.copy()
        env.update(
            GIT_AUTHOR_NAME="Worker preflight test",
            GIT_AUTHOR_EMAIL="worker-preflight@example.invalid",
            GIT_COMMITTER_NAME="Worker preflight test",
            GIT_COMMITTER_EMAIL="worker-preflight@example.invalid",
        )
        subprocess.run(["git", "init", "--quiet", str(repo)], check=True)
        config = repo / ".opencode" / "opencode.jsonc"
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text(config_bytes)
        subprocess.run(
            ["git", "-C", str(repo), "add", ".opencode/opencode.jsonc"], check=True
        )
        subprocess.run(
            [
                "git",
                "-C",
                str(repo),
                "-c",
                "user.name=Worker preflight test",
                "-c",
                "user.email=worker-preflight@example.invalid",
                "commit",
                "--quiet",
                "-m",
                "fixture",
            ],
            check=True,
            env=env,
        )
        return config

    def _run(self, repo):
        return subprocess.run(
            ["bash", str(PREFLIGHT)],
            cwd=repo,
            text=True,
            capture_output=True,
            check=False,
        )

    def test_config_with_conflict_markers_fails(self):
        with tempfile.TemporaryDirectory(prefix="worker-preflight-") as tmp:
            repo = Path(tmp)
            config = self._init_repo_with_config(repo, "{\n  // real config\n}\n")
            config.write_text(
                "{\n<<<<<<< Updated upstream\n}\n=======\n  // stashed\n>>>>>>> Stashed changes\n"
            )
            result = self._run(repo)
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn("merge-conflict markers", result.stderr)
            self.assertIn(".opencode/opencode.jsonc", result.stderr)
            self.assertNotIn("worker-preflight: clean", result.stdout)

    def test_truncated_config_smaller_than_half_head_fails(self):
        with tempfile.TemporaryDirectory(prefix="worker-preflight-") as tmp:
            repo = Path(tmp)
            head_config = "{\n" + ("  // route definitions\n" * 200) + "}\n"
            config = self._init_repo_with_config(repo, head_config)
            config.write_text('{"stub":true}\n')  # far smaller than HEAD
            result = self._run(repo)
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn("truncated stub", result.stderr)
            self.assertIn("less than half", result.stderr)

    def test_intact_config_passes(self):
        with tempfile.TemporaryDirectory(prefix="worker-preflight-") as tmp:
            repo = Path(tmp)
            config = self._init_repo_with_config(
                repo, '{\n  // real config\n  "provider": {"test": {}}\n}\n'
            )
            self.assertIn("real config", config.read_text())
            result = self._run(repo)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("worker-preflight: clean", result.stdout)


if __name__ == "__main__":
    unittest.main()
