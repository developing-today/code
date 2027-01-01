"""Run the recovery script with a real archive and stubbed GitHub endpoints."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import zipfile


class RecoveryTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.site = self.root / "pkgs/id-explorer"
        for folder in ("src", "community"):
            (self.site / folder).mkdir(parents=True)
        self.script = Path(__file__).resolve().with_name("recover-browser.sh")
        repo = {"full_name": "developing-today/code"}
        self.sha = "a" * 40
        self.env = dict(os.environ, GITHUB_REPOSITORY=repo["full_name"],
                        GITHUB_SHA="b" * 40, GITHUB_EVENT_NAME="workflow_dispatch",
                        GITHUB_REF="refs/heads/main", RECOVER_RUN="18",
                        GITHUB_OUTPUT=str(self.root / "output"),
                        GITHUB_STEP_SUMMARY=str(self.root / "summary"),
                        PATH=str(self.root) + ":" + os.environ["PATH"])
        self.command("curl", 'echo \'{"version":"' + self.sha + '"}\'')
        self.command("gh", r"""
case "${!#}" in
  */actions/runs/18) cat "$base/run" ;;
  */jobs\?*) cat "$base/jobs" ;;
  */artifacts\?*) cat "$base/artifacts" ;;
  */compare/*) cat "$base/order" ;;
  */artifacts/7/zip) cat "$base/zip" ;;
  */contents/*) echo '[]' ;;
  *) exit 11 ;;
esac""")
        self.run_info = dict(repository=repo, head_repository=repo, head_sha=self.sha, id=18,
                             head_branch="main", event="push", status="completed", run_attempt=1,
                             path=".github/workflows/id-explorer-deploy.yml", conclusion="failure")
        self.jobs = [dict(name=name, conclusion="success") for name in (
            "candidate", "apps: build and check browser assets",
            "publish: release and verify the public Launchpad",
            "deploy: release the id-explorer Worker")]
        self.jobs.append(dict(name="android: test and package the same offline apps as an unsigned signing input",
                              conclusion="failure"))
        self.jobs.append(dict(name="android-publish: sign and release the Launchpad APK",
                              conclusion="skipped"))
        self.asset = dict(name="id-browser-apps", id=7, expired=False,
                          workflow_run=dict(head_sha=self.sha, id=18, repository_id=42,
                                            head_repository_id=42))
        self.order = "ahead"
        self.bundle()

    def command(self, name, body):
        tool = self.root / name
        tool.write_text('#!/bin/bash\nbase=$(dirname "$0")\n' + body + "\n")
        tool.chmod(0o700)

    def bundle(self, extra=None):
        path = self.root / "zip"
        with zipfile.ZipFile(path, "w") as z:
            for name in ("target.mjs", "portraits.mjs", "appearance.css", "appearance.mjs", "audio.mjs"):
                z.writestr("try/community/" + name, "original")
            if extra:
                z.writestr(extra, "unsafe")
        self.asset.update(size_in_bytes=path.stat().st_size,
                          digest="sha256:" + hashlib.sha256(path.read_bytes()).hexdigest())

    def check(self, success=False):
        for key, obj in dict(run=self.run_info, jobs=dict(total_count=len(self.jobs), jobs=self.jobs),
                             artifacts=dict(artifacts=[self.asset]), order=dict(status=self.order)).items():
            (self.root / key).write_text(json.dumps(obj))
        p = subprocess.run(["bash", self.script], cwd=self.root, env=self.env,
                           capture_output=True, text=True)
        self.assertEqual(success, p.returncode == 0, p.stdout + p.stderr)
        self.assertEqual(success, (self.root / "output").exists())

    def test_recover(self):
        self.check(True)
        self.assertEqual((self.site / "community/appearance.css").read_text(), "original")
        self.assertEqual((self.root / "output").read_text(), f"live={self.sha}\n")

    def test_refuse_wrong_origin(self):
        for key, val in [("head_sha", "c" * 40), ("head_branch", "other"),
                         ("head_repository", {"full_name": "other/code"}),
                         ("event", "pull_request"), ("run_attempt", 2)]:
            old = self.run_info[key]
            self.run_info[key] = val
            self.check()
            self.run_info[key] = old
        self.order = "diverged"
        self.check()

    def test_job_names_match_deploy_workflow(self):
        workflow = (self.script.parents[4] / ".github/workflows/id-explorer-deploy.yml").read_text()
        for job in self.jobs[1:]:
            self.assertIn(f'    name: "{job["name"]}"', workflow)

    def test_refuse_other_results(self):
        for job in self.jobs:
            original = job["conclusion"]
            for result in ("cancelled", "failure", "skipped", "success", None):
                if result != original:
                    with self.subTest(job=job["name"], result=result):
                        job["conclusion"] = result
                        self.check()
            job["conclusion"] = original
        self.jobs.append(dict(name="unrelated", conclusion="skipped"))
        self.check()
        self.jobs.pop()
        self.jobs.pop()
        self.check()

    def test_refuse_relabelled_or_duplicate_jobs(self):
        self.jobs[4]["name"] = "android: test and package the same offline apps for the Fleet signer"
        self.check()
        self.jobs[4]["name"] = "android: test and package the same offline apps as an unsigned signing input"
        self.jobs[3]["name"] += " (unverified)"
        self.check()
        self.jobs[3]["name"] = "deploy: release the id-explorer Worker"
        self.jobs.append(dict(self.jobs[3]))
        self.check()

    def test_refuse_bad_archive(self):
        self.asset["expired"] = True
        self.check()
        self.asset.update(expired=False, digest="sha256:" + "1" * 64)
        self.check()
        self.bundle("try/../../bad")
        self.check()
