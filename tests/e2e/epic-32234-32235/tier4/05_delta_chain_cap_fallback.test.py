"""Tier 4 / Scenario 5 — Incremental Delta Pack Chain Cap & Base Fallback (real git).
Publishes a sequence of commits with --incremental --max-delta-chain 2 and verifies
that once the chain cap is reached, rehost_publish.py automatically falls back to a
fresh self-contained base pack rather than letting the chain grow unboundedly.
"""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "harness"))
from rehost_cli import find_m2_root, make_planned_mirror, make_rclone_env  # noqa: E402

M2_ROOT = find_m2_root()


@unittest.skipUnless(M2_ROOT is not None, "M2 rehost-sync worktree not ready yet")
class TestTier4S5DeltaChainCapFallback(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory(prefix="e2e-t4-s5-")
        self.root = Path(self.tmp.name)
        self.env, self.store = make_rclone_env(self.root)
        self.pub = M2_ROOT / "infra/github-backup/bin/rehost_publish.py"

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_delta_chain_cap_falls_back_to_base_pack(self) -> None:
        """Oracle: PROJECT.md F10 — max-delta-chain=2 forces a base pack fallback on overflow."""
        repo = "developing-today/chain-cap"
        seen_incremental = []
        for step in range(4):
            make_planned_mirror(
                self.root, "developing-today", "chain-cap", extra_commits=1
            )
            res = subprocess.run(
                [
                    sys.executable,
                    str(self.pub),
                    "--repo",
                    repo,
                    "--bucket",
                    "fleet-git-rehost",
                    "--root",
                    str(self.root),
                    "--incremental",
                    "--max-delta-chain",
                    "2",
                    "--max-delta-ratio",
                    "1.0",
                ],
                env=self.env,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res.returncode, 0, f"step {step} failed: {res.stderr}")
            refs = json.loads(
                (self.store / f"fleet-git-rehost/{repo}/refs.json").read_text()
            )
            seen_incremental.append(bool(refs.get("incremental", False)))
            gen_manifest = json.loads(
                (
                    self.store
                    / f"fleet-git-rehost/{repo}/generations/{refs['generation_id']}/manifest.json"
                ).read_text()
            )
            # Every manifest MUST keep delta count <= max_delta_chain (2)
            delta_count = sum(
                1 for p in gen_manifest.get("packs", []) if p.get("kind") == "delta"
            )
            self.assertLessEqual(
                delta_count,
                2,
                f"delta chain exceeded cap at step {step}: {gen_manifest}",
            )

        # First generation is always base; after exceeding cap, at least one subsequent publish falls back to base
        self.assertFalse(seen_incremental[0], "first publish must be a base pack")
        self.assertIn(
            False,
            seen_incremental[1:],
            f"expected base fallback within 4 steps: {seen_incremental}",
        )


if __name__ == "__main__":
    unittest.main()
