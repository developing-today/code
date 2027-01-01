"""Regression tests for the nightly Nix artifact handoff.

Oracles: the cache verdict is independent of heavy test verdicts, and only
a live, nonempty artifact from the requested run and attempt is admissible.
"""

import json
import os
from pathlib import Path
import subprocess
import textwrap
import unittest


WORKFLOW = (Path(__file__).resolve().parents[1] / "workflows" / "id-e2e-nightly.yml").read_text()
WARMUP, MATRIX = WORKFLOW.split("\n  warmup:\n", 1)[1].split("\n  check:\n", 1)


class NightlyCacheTest(unittest.TestCase):
    def test_unmasked_handoff_and_cold_fallback(self):
        self.assertNotIn("continue-on-error:", WARMUP)
        self.assertIn("if-no-files-found: error", WARMUP)
        self.assertIn("nix store verify", WARMUP)
        self.assertIn("!cancelled()", MATRIX.split("runs-on:", 1)[0])
        self.assertIn("needs.warmup.outputs.cargo_ok == 'success'", MATRIX)
        handoff = MATRIX.split("- uses: actions/download-artifact@", 1)[1].split("timeout-minutes:", 1)[0]
        self.assertNotIn("continue-on-error:", handoff)
        self.assertIn("needs.warmup.result == 'success'", handoff)
        self.assertIn("needs.warmup.outputs.cache_id", handoff)
        self.assertIn("--max-jobs 0", handoff)
        for step in ("download", "prefill"):
            self.assertIn(f"steps.{step}.outcome == 'failure'", handoff)

    def test_no_per_path_cache_clients(self):
        self.assertNotIn("magic-nix-cache-action@", WORKFLOW)
        self.assertIn("actions/cache/save@", WARMUP)
        self.assertIn("fallback = true", MATRIX)

    def test_planted_check_only_reuses_crane_inputs(self):
        planted = MATRIX.split("- name: Resolve planted check", 1)[1].split("- uses: actions/download-artifact@", 1)[0]
        self.assertIn("for package in check-cargo-artifacts check-cargo-vendor-dir", planted)
        self.assertNotIn("id-web-unchecked", planted)
        self.assertNotIn("#checks.", planted)
        self.assertIn("nix build --no-link --max-jobs 0", planted)
        self.assertIn("nix store verify", planted)
        self.assertIn("id-check-cargo-nix-cache-v4-", planted)
        self.assertIn("steps.planted_deps.outputs.save == 'true'", planted)
        for step in ("planted_key", "planted_restore", "planted_deps", "planted_save"):
            self.assertIn(f"steps.{step}.outcome == 'failure'", MATRIX)

    def test_publication_receipt(self):
        # Execute the actual workflow check against a local stand-in for gh.
        verifier = WARMUP.split("- name: Verify the published artifact", 1)[1]
        script = textwrap.dedent(verifier.split("run: |\n", 1)[1].split("\n      - ", 1)[0])
        fixture = {
            "id": 420,
            "name": "id-nightly-nix-cache-2",
            "workflow_run": {"id": 70},
            "size_in_bytes": 25,
            "expired": False,
        }
        for change in (
            {},
            {"id": 421},
            {"name": "id-nightly-nix-cache-1"},
            {"workflow_run": {"id": 71}},
            {"size_in_bytes": 0},
            {"size_in_bytes": "unknown"},
            {"expired": True},
        ):
            with self.subTest(change=change):
                proc = subprocess.run(
                    ["bash", "-c", 'gh() { echo "$DATA"; }\nsleep() { :; }\n' + script],
                    env={
                        "PATH": os.environ["PATH"],
                        "DATA": json.dumps(fixture | change),
                        "ARTIFACT_ID": "420",
                        "GITHUB_RUN_ID": "70",
                        "GITHUB_RUN_ATTEMPT": "2",
                        "GITHUB_REPOSITORY": "example/repo",
                        "GITHUB_STEP_SUMMARY": os.devnull,
                    },
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                self.assertEqual(proc.returncode, int(bool(change)), proc.stderr + proc.stdout)


if __name__ == "__main__":
    unittest.main()
