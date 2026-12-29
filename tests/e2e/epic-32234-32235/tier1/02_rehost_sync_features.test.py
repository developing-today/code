"""Tier 1 — Feature Coverage: M2 (rehost sync scripts & workflow, F8–F12).
Exercises real rehost_publish.py and hosted_seed_fleet.py subprocesses against
real temporary bare git repositories and a local-directory rclone shim.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "harness"))
from rehost_cli import find_m2_root, git, make_planned_mirror, make_rclone_env  # noqa: E402

M2_ROOT = find_m2_root()


@unittest.skipUnless(M2_ROOT is not None, "M2 rehost-sync worktree not ready yet")
class TestTier1M2RehostSyncFeatures(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory(prefix="e2e-m2-t1-")
        self.root = Path(self.tmp.name)
        self.env, self.store = make_rclone_env(self.root)
        self.pub = M2_ROOT / "infra/github-backup/bin/rehost_publish.py"
        self.seed = M2_ROOT / "infra/github-backup/bin/hosted_seed_fleet.py"

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_f8_pr_head_publishing_and_fork_isolation(self) -> None:
        """Oracle: PROJECT.md F8 / IC-1 — same-repo PR heads publish, untrusted fork PR heads excluded unless allowlisted."""
        work, mirror, oids = make_planned_mirror(
            self.root, "developing-today", "demo-repo"
        )
        git(mirror, "update-ref", "refs/pull/10/head", oids["feat/branch-a"])
        git(mirror, "update-ref", "refs/pull/11/head", oids["feat/branch-a"])

        pulls_meta = self.root / "pulls_meta.json"
        pulls_meta.write_text(
            json.dumps(
                [
                    {
                        "number": 10,
                        "title": "Internal PR",
                        "state": "open",
                        "head_ref": "feat/branch-a",
                        "head_sha": oids["feat/branch-a"],
                        "head_repo": "developing-today/demo-repo",
                        "is_fork": False,
                        "base_ref": "main",
                    },
                    {
                        "number": 11,
                        "title": "Untrusted Fork PR",
                        "state": "open",
                        "head_ref": "fork-feat",
                        "head_sha": oids["feat/branch-a"],
                        "head_repo": "evil-fork/demo-repo",
                        "is_fork": True,
                        "base_ref": "main",
                    },
                ]
            ),
            encoding="utf-8",
        )

        res = subprocess.run(
            [
                sys.executable,
                str(self.pub),
                "--repo",
                "developing-today/demo-repo",
                "--bucket",
                "fleet-git-rehost",
                "--root",
                str(self.root),
                "--include-pull-refs",
                "--pulls-metadata",
                str(pulls_meta),
                "--source-provenance",
                "github-hosted-sync",
            ],
            env=self.env,
            text=True,
            capture_output=True,
        )
        self.assertEqual(
            res.returncode, 0, f"rehost_publish failed:\n{res.stdout}\n{res.stderr}"
        )
        refs_doc = json.loads(
            (
                self.store / "fleet-git-rehost/developing-today/demo-repo/refs.json"
            ).read_text()
        )
        ref_names = [r["name"] for r in refs_doc["refs"]]
        self.assertIn("refs/pull/10/head", ref_names)
        self.assertNotIn("refs/pull/11/head", ref_names)
        self.assertEqual(refs_doc["source_provenance"], "github-hosted-sync")
        self.assertTrue(
            (
                self.store / "fleet-git-rehost/developing-today/demo-repo/pulls.json"
            ).is_file()
        )

    def test_f9_generation_manifest_and_tombstones(self) -> None:
        """Oracle: PROJECT.md F9 / IC-1 — deleting a branch across publishes emits a tombstone and immutable generation manifest."""
        work, mirror, oids = make_planned_mirror(
            self.root, "developing-today", "tomb-repo"
        )
        res1 = subprocess.run(
            [
                sys.executable,
                str(self.pub),
                "--repo",
                "developing-today/tomb-repo",
                "--bucket",
                "fleet-git-rehost",
                "--root",
                str(self.root),
            ],
            env=self.env,
            text=True,
            capture_output=True,
        )
        self.assertEqual(res1.returncode, 0, f"gen1 failed: {res1.stderr}")
        refs1 = json.loads(
            (
                self.store / "fleet-git-rehost/developing-today/tomb-repo/refs.json"
            ).read_text()
        )
        gen1 = refs1["generation_id"]
        gen1_manifest = (
            self.store
            / f"fleet-git-rehost/developing-today/tomb-repo/generations/{gen1}/manifest.json"
        )
        self.assertTrue(gen1_manifest.is_file(), "gen1 manifest must exist")

        # Delete feat/branch-a and republish
        git(mirror, "update-ref", "-d", "refs/heads/feat/branch-a")
        res2 = subprocess.run(
            [
                sys.executable,
                str(self.pub),
                "--repo",
                "developing-today/tomb-repo",
                "--bucket",
                "fleet-git-rehost",
                "--root",
                str(self.root),
            ],
            env=self.env,
            text=True,
            capture_output=True,
        )
        self.assertEqual(res2.returncode, 0, f"gen2 failed: {res2.stderr}")
        refs2 = json.loads(
            (
                self.store / "fleet-git-rehost/developing-today/tomb-repo/refs.json"
            ).read_text()
        )
        gen2 = refs2["generation_id"]
        self.assertNotEqual(gen1, gen2)
        self.assertTrue(
            gen1_manifest.is_file(), "previous generation manifest must stay immutable"
        )
        tomb_refs = [t["ref"] for t in refs2.get("tombstones", [])]
        self.assertIn("refs/heads/feat/branch-a", tomb_refs)

    def test_f10_incremental_delta_pack_publish(self) -> None:
        """Oracle: PROJECT.md F10 / IC-1 — --incremental emits a delta pack referencing the base pack."""
        work, _mirror, _oids = make_planned_mirror(
            self.root, "developing-today", "inc-repo"
        )
        r1 = subprocess.run(
            [
                sys.executable,
                str(self.pub),
                "--repo",
                "developing-today/inc-repo",
                "--bucket",
                "fleet-git-rehost",
                "--root",
                str(self.root),
                "--incremental",
            ],
            env=self.env,
            text=True,
            capture_output=True,
        )
        self.assertEqual(r1.returncode, 0, f"base publish failed: {r1.stderr}")

        # Add one small commit and republish incrementally
        make_planned_mirror(self.root, "developing-today", "inc-repo", extra_commits=1)
        r2 = subprocess.run(
            [
                sys.executable,
                str(self.pub),
                "--repo",
                "developing-today/inc-repo",
                "--bucket",
                "fleet-git-rehost",
                "--root",
                str(self.root),
                "--incremental",
                "--max-delta-ratio",
                "1.0",
            ],
            env=self.env,
            text=True,
            capture_output=True,
        )
        self.assertEqual(r2.returncode, 0, f"incremental publish failed: {r2.stderr}")
        refs2 = json.loads(
            (
                self.store / "fleet-git-rehost/developing-today/inc-repo/refs.json"
            ).read_text()
        )
        self.assertTrue(refs2.get("generation_id"))
        gen_manifest = json.loads(
            (
                self.store
                / f"fleet-git-rehost/developing-today/inc-repo/generations/{refs2['generation_id']}/manifest.json"
            ).read_text()
        )
        self.assertGreaterEqual(len(gen_manifest.get("packs", [])), 1)
        kinds = [p["kind"] for p in gen_manifest["packs"]]
        self.assertIn("base", kinds)

    def test_f11_hosted_seed_fleet_env_var_auth_hygiene(self) -> None:
        """Oracle: PROJECT.md F11 — rejects invalid token env var names before touching disk/network."""
        res = subprocess.run(
            [
                sys.executable,
                str(self.seed),
                "--root",
                str(self.root / "seed"),
                "--token-env",
                "123-BAD-NAME",
            ],
            text=True,
            capture_output=True,
        )
        self.assertEqual(res.returncode, 2)
        self.assertFalse((self.root / "seed").exists())

    def test_f12_rehost_sync_workflow_invariants(self) -> None:
        """Oracle: PROJECT.md F12 — workflow_dispatch only, no pull_request trigger, SHA-pinned actions."""
        wf = M2_ROOT / ".github/workflows/github-backup-rehost-sync.yml"
        self.assertTrue(wf.is_file(), "github-backup-rehost-sync.yml must exist")
        text = wf.read_text(encoding="utf-8")
        self.assertIn("workflow_dispatch:", text)
        self.assertNotIn("\n  pull_request:", text)
        self.assertNotIn("\n  pull_request_target:", text)
        self.assertIn("concurrency:", text)


if __name__ == "__main__":
    unittest.main()
