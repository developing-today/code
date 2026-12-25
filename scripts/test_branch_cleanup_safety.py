"""Regression tests for branch-cleanup safety (#24427).

Oracles: local bare-Git ref state after a conditional delete; the open-PR
protection contract fails when the result count reaches the configured ceiling.
Run: python3 -I -m unittest discover -s scripts -p 'test_branch_cleanup_safety.py' -v
"""

import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "branch_cleanup_safety.py"
WORKFLOW = ROOT / ".github" / "workflows" / "branch-cleanup.yml"


def run_git(*args, cwd=None, check=True):
    return subprocess.run(
        ["git", *args], cwd=cwd, text=True, capture_output=True, check=check
    )


def run_helper(*args, cwd=None):
    return subprocess.run(
        [sys.executable, "-I", str(SCRIPT), *args],
        cwd=cwd,
        check=False,
        text=True,
        capture_output=True,
    )


class OpenPrProtectionTests(unittest.TestCase):
    def validate(self, records, limit):
        with tempfile.TemporaryDirectory(prefix="branch-cleanup-prs-") as tmp:
            source = pathlib.Path(tmp) / "open-prs.json"
            source.write_text(json.dumps(records), encoding="utf-8")
            return run_helper(
                "validate-open-prs", "--input", str(source), "--limit", str(limit)
            )

    def test_under_ceiling_emits_all_heads_and_bases(self):
        # Oracle: every open PR contributes both protected refs to the output.
        records = [
            {"headRefName": "feature/a", "baseRefName": "main"},
            {"headRefName": "feature/b", "baseRefName": "release"},
        ]

        result = self.validate(records, limit=3)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            json.loads(result.stdout),
            {"heads": ["feature/a", "feature/b"], "bases": ["main", "release"]},
        )

    def test_result_at_ceiling_fails_closed(self):
        # Oracle: reaching the CLI result ceiling makes completeness uncertain;
        # the workflow must stop before candidate deletion.
        records = [
            {"headRefName": f"feature/{i}", "baseRefName": "main"} for i in range(3)
        ]

        result = self.validate(records, limit=3)

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("ceiling", result.stderr.lower())
        self.assertEqual(result.stdout, "")

    def test_missing_pr_ref_fails_closed(self):
        # Oracle: malformed protection data cannot be treated as an empty
        # protected-ref set.
        result = self.validate([{"headRefName": "feature/a"}], limit=3)

        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, "")

    def test_unknown_option_is_rejected_before_input_read(self):
        # Oracle: operator arguments are parsed strictly before file access.
        result = run_helper(
            "validate-open-prs",
            "--input",
            "/this/path/does/not/exist",
            "--limit",
            "3",
            "--typo",
        )

        self.assertEqual(result.returncode, 2)
        self.assertIn("unrecognized arguments", result.stderr)
        self.assertNotIn("No such file", result.stderr)

    def test_workflow_validates_open_prs_before_any_delete(self):
        text = WORKFLOW.read_text(encoding="utf-8")

        self.assertIn("open_pr_result_limit=1000", text)
        self.assertIn('gh pr list --state open --limit "$open_pr_result_limit"', text)
        validate_at = text.index("branch_cleanup_safety.py validate-open-prs")
        delete_at = text.index("branch_cleanup_safety.py delete-branch")
        self.assertLess(validate_at, delete_at)
        self.assertIn('candidate_sha["$candidate"]', text)
        self.assertIn('--expected-sha "${candidate_sha[$branch]}"', text)
        self.assertNotIn('git push origin --delete "$branch"', text)
        self.assertIn("default: true", text)
        self.assertIn("max_deletions=50", text)


class ConditionalDeleteTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="branch-cleanup-cas-")
        self.root = pathlib.Path(self.tmp.name)
        self.remote = self.root / "remote.git"
        self.seed = self.root / "seed"
        self.racer = self.root / "racer"
        run_git("init", "--bare", str(self.remote))
        run_git("clone", str(self.remote), str(self.seed))
        self.configure(self.seed)
        (self.seed / "tracked.txt").write_text("inspected\n", encoding="utf-8")
        run_git("add", "tracked.txt", cwd=self.seed)
        run_git("commit", "-m", "inspected tip", cwd=self.seed)
        run_git("branch", "-M", "candidate", cwd=self.seed)
        run_git("push", "-u", "origin", "candidate", cwd=self.seed)
        self.inspected_sha = run_git(
            "rev-parse", "refs/remotes/origin/candidate", cwd=self.seed
        ).stdout.strip()
        run_git("clone", "--branch", "candidate", str(self.remote), str(self.racer))
        self.configure(self.racer)

    def tearDown(self):
        self.tmp.cleanup()

    @staticmethod
    def configure(path):
        run_git("config", "user.name", "branch-cleanup-test", cwd=path)
        run_git("config", "user.email", "branch-cleanup-test@example.invalid", cwd=path)

    def remote_sha(self):
        result = run_git("ls-remote", str(self.remote), "refs/heads/candidate")
        return result.stdout.split()[0] if result.stdout else None

    def invoke_delete(self, expected_sha, *options):
        return run_helper(
            "delete-branch",
            "--branch",
            "candidate",
            "--expected-sha",
            expected_sha,
            *options,
            cwd=self.seed,
        )

    def test_intervening_remote_update_survives_conditional_delete(self):
        # Oracle: a remote ref that changed after inspection remains present
        # at the new SHA when the compare-and-delete is attempted.
        (self.racer / "tracked.txt").write_text("new unique work\n", encoding="utf-8")
        run_git("commit", "-am", "concurrent unique update", cwd=self.racer)
        run_git("push", "origin", "candidate", cwd=self.racer)
        updated_sha = run_git("rev-parse", "HEAD", cwd=self.racer).stdout.strip()

        result = self.invoke_delete(self.inspected_sha, "--delete")

        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.remote_sha(), updated_sha)

    def test_workflow_aborts_at_open_pr_ceiling_without_deleting(self):
        # Oracle: execute the workflow's actual shell body with a local origin
        # and a capped mocked gh response; the candidate must survive, even
        # though merged-PR evidence would otherwise make it eligible.
        run_git("branch", "main", cwd=self.seed)
        run_git("push", "origin", "main", cwd=self.seed)
        (self.seed / "scripts").mkdir()
        shutil.copy(SCRIPT, self.seed / "scripts" / SCRIPT.name)
        fake_bin = self.root / "bin"
        fake_bin.mkdir()
        gh = fake_bin / "gh"
        gh.write_text(
            "#!/usr/bin/env python3\n"
            "import json, sys\n"
            "if 'open' in sys.argv:\n"
            "    if '--jq' in sys.argv:\n"
            "        value = 'unrelated' if 'headRefName' in sys.argv[-1] else 'main'\n"
            "        print('\\n'.join([value] * 1000))\n"
            "    else:\n"
            "        print(json.dumps([{'headRefName': 'unrelated', "
            "'baseRefName': 'main'}] * 1000))\n"
            "else:\n"
            "    print('candidate\\t2000-01-01T00:00:00Z')\n",
            encoding="utf-8",
        )
        gh.chmod(0o755)
        workflow_text = WORKFLOW.read_text(encoding="utf-8")
        body = workflow_text.split("        run: |\n", 1)[1]
        shell = "\n".join(
            line[10:] if line.startswith(" " * 10) else line
            for line in body.splitlines()
        )
        env = dict(os.environ)
        env.update(
            PATH=str(fake_bin) + os.pathsep + env["PATH"],
            DEFAULT_BRANCH="main",
            EVENT_NAME="workflow_dispatch",
            LIVE_VAR="",
            DRY_RUN_INPUT="false",
            INACTIVE_DAYS_INPUT="14",
            GITHUB_STEP_SUMMARY=str(self.root / "summary.md"),
        )

        result = subprocess.run(
            ["bash", "-c", shell],
            cwd=self.seed,
            env=env,
            check=False,
            capture_output=True,
            text=True,
        )

        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("ceiling", result.stderr)
        self.assertNotIn("DELETED:", result.stdout)
        self.assertEqual(self.remote_sha(), self.inspected_sha)

    def test_matching_remote_sha_can_be_deleted(self):
        # Oracle: an unchanged candidate is removable only when its remote
        # value still equals the inspected SHA.
        result = self.invoke_delete(self.inspected_sha, "--delete")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIsNone(self.remote_sha())

    def test_default_mode_is_dry_run(self):
        # Oracle: the helper's default path does not mutate even a local remote.
        result = self.invoke_delete(self.inspected_sha)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("WOULD-DELETE", result.stdout)
        self.assertEqual(self.remote_sha(), self.inspected_sha)


if __name__ == "__main__":
    unittest.main(verbosity=2)
