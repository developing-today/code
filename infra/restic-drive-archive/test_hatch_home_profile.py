"""Rehearse retries with entirely generated repositories on the hosted tester."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from check_profile_gate import backlog, check_environment
from hatch_home_plan import PlanError, seal


class TestGate(unittest.TestCase):
    def test_only_main_and_independent_reviewer(self):
        environment = {
            "name": "hatch-home-archive-rehearsal",
            "deployment_branch_policy": {
                "protected_branches": False,
                "custom_branch_policies": True,
            },
            "protection_rules": [
                {
                    "type": "required_reviewers",
                    "prevent_self_review": True,
                    "reviewers": [{}],
                }
            ],
        }
        rules = {
            "total_count": 1,
            "branch_policies": [{"name": "main", "type": "branch"}],
        }
        check_environment(environment, rules)
        for env, policy in (
            ({}, rules),
            (dict(environment, protection_rules=[]), rules),
            (
                environment,
                dict(rules, branch_policies=[{"name": "main", "type": "tag"}]),
            ),
            (
                environment,
                dict(rules, branch_policies=[{"name": "*", "type": "branch"}]),
            ),
        ):
            with self.subTest(env=env, policy=policy), self.assertRaises(PlanError):
                check_environment(env, policy)


class LocalSyntheticRepositories(unittest.TestCase):
    def test_partial_copy_then_retry(self):
        binary = shutil.which("restic")
        if binary is None:
            self.skipTest(
                "fixture needs Restic; exact Fleet dispatch installs the pinned version"
            )
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            src, dst = root / "source", root / "destination"
            env = {"PATH": os.environ["PATH"], "RESTIC_CACHE_DIR": str(root / "cache")}

            def restic(repo, *args, input_bytes=None):
                pwd = "synthetic-source" if repo == src else "synthetic-destination"
                run = subprocess.run(
                    [binary, "-r", str(repo), *map(str, args)],
                    input=input_bytes,
                    env=dict(
                        env,
                        RESTIC_PASSWORD=pwd,
                        RESTIC_FROM_PASSWORD="synthetic-source",
                    ),
                    capture_output=True,
                    check=False,
                )
                if run.returncode:
                    self.fail(
                        "Synthetic Restic fixture command failed: "
                        + str(args[0])
                        + ": "
                        + run.stderr.decode()
                    )
                return run.stdout

            restic(src, "init")
            restic(dst, "init", "--from-repo", src, "--copy-chunker-params")
            for name in ("a", "b"):
                restic(
                    src,
                    "backup",
                    "--stdin",
                    "--stdin-filename",
                    "/home/hatch/" + name,
                    "--tag",
                    "sandbox-home",
                    input_bytes=("synthetic-" + name).encode(),
                )

            def rows(repo):
                return json.loads(restic(repo, "snapshots", "--json") or b"[]")

            before = rows(src)
            ids = sorted(r["id"] for r in before)
            source_config = json.loads(restic(src, "cat", "config"))
            archive_config = json.loads(restic(dst, "cat", "config"))
            manifest = seal(source_config, archive_config, before, 2)

            def todo():
                return backlog(
                    manifest, source_config, archive_config, rows(src), rows(dst), ids
                )

            self.assertEqual(todo(), ids)
            restic(dst, "copy", "--no-lock", "--from-repo", src, ids[0])
            self.assertEqual(todo(), ids[1:])
            # Simulate resuming from fresh destination readback, not an
            # in-memory or self-reported success status.
            restic(dst, "copy", "--no-lock", "--from-repo", src, *todo())
            self.assertEqual(todo(), [])
            restic(dst, "copy", "--no-lock", "--from-repo", src, *ids)
            self.assertEqual(todo(), [])
            self.assertEqual(len(rows(dst)), 2)
            self.assertEqual(rows(src), before)
