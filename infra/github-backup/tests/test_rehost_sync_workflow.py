#!/usr/bin/env python3
"""Static contract tests for github-backup-rehost-sync.yml (F12 / #32234).

Oracle: the event-driven rehost sync workflow is workflow_dispatch-only (no
pull_request, pull_request_target, merge_group, or schedule triggers), grants
contents: read only, coalesces per repo with cancel-in-progress: false, pins
every external action to the exact 40-hex commit SHAs used by sibling backup
workflows, separates R2_REHOST_* secrets from legacy R2_* secrets, avoids
direct shell interpolation of workflow inputs, and lists the exact FLEET_REPOS
allowlist.

Run: python3 infra/github-backup/tests/test_rehost_sync_workflow.py
"""

import pathlib
import re
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[3]
BIN = ROOT / "infra/github-backup/bin"
sys.path.insert(0, str(BIN))

from plain_mirror import FLEET_REPOS

WORKFLOW = ROOT / ".github/workflows/github-backup-rehost-sync.yml"
PUBLISHER = ROOT / ".github/workflows/github-backup-hosted-publisher.yml"
TESTS_WF = ROOT / ".github/workflows/github-backup-tests.yml"


class RehostSyncWorkflowTests(unittest.TestCase):
    def setUp(self):
        self.text = WORKFLOW.read_text(encoding="utf-8")

    def test_valid_yaml_if_pyyaml_installed(self):
        # Oracle: workflow parses cleanly as a YAML mapping with required top-level keys.
        try:
            import yaml
        except ImportError:
            self.skipTest("PyYAML not installed in stdlib environment")
        data = yaml.safe_load(self.text)
        self.assertIsInstance(data, dict)
        # PyYAML parses bare `on` as boolean True.
        triggers = data.get("on", data.get(True))
        self.assertEqual(set(triggers.keys()), {"workflow_dispatch"})
        self.assertEqual(data.get("permissions"), {"contents": "read"})
        self.assertEqual(data["concurrency"]["cancel-in-progress"], False)

    def test_dispatch_only_no_pr_or_schedule_trigger(self):
        # Oracle: workflow_dispatch is the sole trigger; no PR/merge_group/cron triggers.
        self.assertRegex(self.text, r"(?m)^on:\n  workflow_dispatch:\n")
        for forbidden in ("pull_request:", "pull_request_target:", "merge_group:", "schedule:", "cron:"):
            self.assertNotRegex(self.text, rf"(?m)^\s*{re.escape(forbidden)}")

    def test_permissions_and_coalescing_concurrency(self):
        # Oracle: least-privilege contents: read and per-repo coalesced queue.
        self.assertRegex(self.text, r"(?m)^permissions:\n  contents: read$")
        self.assertNotIn("contents: write", self.text)
        self.assertRegex(
            self.text,
            r"(?m)^concurrency:\n  group: github-backup-rehost-sync-\$\{\{ inputs\.repo \}\}\n  cancel-in-progress: false$",
        )
        self.assertIn(
            "if: github.repository == 'developing-today/code' && github.ref == 'refs/heads/main'",
            self.text,
        )

    def test_actions_are_sha_pinned_matching_sibling_workflows(self):
        # Oracle: every uses: is pinned to a 40-hex commit SHA matching the
        # canonical pins already approved in sibling github-backup workflows.
        uses = re.findall(r"(?m)^\s*(?:- )?uses: (\S+)", self.text)
        self.assertGreaterEqual(len(uses), 2)
        sibling_text = PUBLISHER.read_text(encoding="utf-8") + "\n" + TESTS_WF.read_text(encoding="utf-8")
        sibling_pins = {}
        for ref in re.findall(r"(?m)^\s*(?:- )?uses: (\S+)", sibling_text):
            action, sha = ref.split("@", 1)
            sibling_pins[action] = sha
        for ref in uses:
            self.assertRegex(ref, r"^[\w.-]+/[\w./-]+@[0-9a-f]{40}$")
            action, sha = ref.split("@", 1)
            self.assertIn(action, sibling_pins)
            self.assertEqual(sha, sibling_pins[action])

    def test_repo_allowlist_matches_fleet_repos(self):
        # Oracle: dispatch choice options match plain_mirror.FLEET_REPOS exactly.
        block = re.search(r"(?ms)^      repo:\n(.*?)(?=^      incremental:)", self.text)
        self.assertIsNotNone(block)
        options = re.findall(r"(?m)^          - (\S+)$", block.group(1))
        self.assertEqual(tuple(options), FLEET_REPOS)

    def test_r2_rehost_secret_separation_and_no_shell_input_interpolation(self):
        # Oracle: uses only R2_REHOST_* secrets (never legacy R2_*), sets
        # bucket-scoped rclone flags, and never interpolates inputs.* in run:.
        self.assertIn("secrets.R2_REHOST_ACCESS_KEY_ID", self.text)
        self.assertIn("secrets.R2_REHOST_SECRET_ACCESS_KEY", self.text)
        self.assertNotIn("secrets.R2_ACCESS_KEY_ID", self.text)
        self.assertNotIn("secrets.R2_SECRET_ACCESS_KEY", self.text)
        self.assertIn("RCLONE_CONFIG_R2BAK_REGION: auto", self.text)
        self.assertIn('RCLONE_CONFIG_R2BAK_NO_CHECK_BUCKET: "true"', self.text)
        self.assertIn("GITHUB_STEP_SUMMARY", self.text)
        self.assertIn("Remove ephemeral backup root", self.text)

        # Ensure ${{ inputs.* }} never appears inside run: script bodies.
        for match in re.finditer(r"(?m)^        run: \|\n((?:          .*\n|\s*\n)*)", self.text):
            self.assertNotIn("${{ inputs.", match.group(1))

    def test_invokes_expected_drivers_in_order(self):
        # Oracle: seed -> publish -> verify -> cleanup order preserved.
        seed = self.text.index("infra/github-backup/bin/hosted_seed_fleet.py")
        pub = self.text.index("infra/github-backup/bin/rehost_publish.py")
        ver = self.text.index("infra/github-backup/bin/verify_rehost_clones.py")
        clean = self.text.index("Remove ephemeral backup root")
        self.assertLess(seed, pub)
        self.assertLess(pub, ver)
        self.assertLess(ver, clean)
        self.assertIn("--source-provenance github-hosted-sync", self.text)
        self.assertIn("--stale-after-seconds 3600", self.text)
        self.assertIn("--incremental", self.text)
        self.assertIn("--include-pull-refs", self.text)

    def test_incremental_default_false_and_pr_pagination_follows_link_next(self):
        # Oracle: incremental defaults to false until M3 conjunctive delta selection
        # deploys live, and PR metadata fetches all open PRs via Link rel="next".
        inc_block = re.search(
            r"(?ms)^      incremental:\n(.*?)(?=^      include_pull_refs:)", self.text
        )
        self.assertIsNotNone(inc_block)
        self.assertRegex(inc_block.group(1), r"(?m)^        default: false$")
        self.assertIn('rel="next"', self.text)
        self.assertIn("state=open", self.text)
        self.assertIn("state=closed", self.text)


if __name__ == "__main__":
    unittest.main()
