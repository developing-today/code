#!/usr/bin/env python3
"""Hosted plain-mirror workflow contract.

Oracle: the workflow file and schedule registry must agree on the exact
daily cadence; the only triggers are manual dispatch and that schedule; the
publisher uses an immutable, repository-scoped App token and the strict
hosted-source and plain-mirror drivers. This is a wiring check, not proof of
a live publish (which is recorded from the Actions run).

Run: python3 -I infra/github-backup/tests/test_hosted_publisher_workflow.py
"""

import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[3]
WORKFLOW = ROOT / ".github/workflows/github-backup-hosted-publisher.yml"
REGISTRY = ROOT / "doc/fleet-schedule-registry.md"


class HostedPublisherWorkflowTests(unittest.TestCase):
    def test_each_r2_publisher_uses_bucket_scoped_remote_settings(self):
        # Oracle: the proven laptop/probe remote contract skips HeadBucket,
        # which the bucket-scoped R2 token cannot perform (#15511).
        workflow = WORKFLOW.read_text()
        steps = re.split(r"(?m)^      - name: ", workflow)
        for name in ("Upload verified R2 bundles", "Publish verified rehost packs"):
            with self.subTest(step=name):
                step = next(step for step in steps if step.startswith(name + "\n"))
                self.assertRegex(
                    step, r"(?m)^          RCLONE_CONFIG_R2BAK_REGION: auto$"
                )
                self.assertRegex(
                    step,
                    r'(?m)^          RCLONE_CONFIG_R2BAK_NO_CHECK_BUCKET: "true"$',
                )

    def test_rehost_uses_its_own_bucket_scoped_credentials(self):
        workflow = WORKFLOW.read_text()
        steps = re.split(r"(?m)^      - name: ", workflow)
        bundles = next(
            step for step in steps if step.startswith("Upload verified R2 bundles\n")
        )
        rehost = next(
            step for step in steps if step.startswith("Publish verified rehost packs\n")
        )
        run_r2 = (ROOT / "infra/github-backup/systemd/run-r2.sh").read_text()
        run_rehost = (ROOT / "infra/github-backup/systemd/run-rehost.sh").read_text()

        # Oracle: each writer's credentials are scoped to its destination;
        # the bundle uploader cannot write the separate rehost bucket.
        self.assertIn("secrets.R2_ACCESS_KEY_ID", bundles)
        self.assertIn("secrets.R2_SECRET_ACCESS_KEY", bundles)
        self.assertIn("secrets.R2_REHOST_ACCESS_KEY_ID", rehost)
        self.assertIn("secrets.R2_REHOST_SECRET_ACCESS_KEY", rehost)
        self.assertNotIn("secrets.R2_ACCESS_KEY_ID", rehost)
        self.assertNotIn("secrets.R2_SECRET_ACCESS_KEY", rehost)
        self.assertIn("cloudflare.r2-backups-access-key-id", run_r2)
        self.assertIn("cloudflare.r2-backups-secret-access-key", run_r2)
        self.assertIn("cloudflare.r2-rehost-access-key-id", run_rehost)
        self.assertIn("cloudflare.r2-rehost-secret-access-key", run_rehost)

    def test_workflow_is_dispatchable_scheduled_and_registered(self):
        workflow = WORKFLOW.read_text()
        registry = REGISTRY.read_text()

        self.assertRegex(
            workflow,
            r"(?m)^on:\n  workflow_dispatch:\n    inputs:\n      bundle_target:$",
        )
        self.assertRegex(
            workflow,
            r"(?ms)^      bundle_target:\n(?:(?!^  schedule:).)*?^        default: drive$",
        )
        bundle_target = re.search(
            r"(?ms)^      bundle_target:\n(.*?)(?=^  schedule:)", workflow
        )
        self.assertIsNotNone(bundle_target)
        for option in ("r2", "drive", "both"):
            self.assertRegex(bundle_target.group(1), rf"(?m)^          - {option}$")
        self.assertRegex(bundle_target.group(1), r"(?m)^        required: true$")
        self.assertRegex(
            workflow,
            r'(?m)^  schedule:\n    - cron: "17 4 \* \* \*"$',
        )
        self.assertNotRegex(workflow, r"(?m)^\s*(pull_request|pull_request_target):")
        self.assertRegex(
            registry,
            r"(?m)^\| `github-backup-hosted-publisher` \(`\.github/workflows/github-backup-hosted-publisher\.yml`\) \| developing-today/code \| `17 4 \* \* \*` \(daily 04:17 UTC\) \+ `workflow_dispatch`\s*\|",
        )

    def test_publisher_uses_scoped_immutable_token_and_verified_drivers(self):
        workflow = WORKFLOW.read_text()

        # Require a full commit pin, not one particular commit: dependency
        # bumps move the pins, and a tag or branch could be repointed.
        uses = re.findall(r"(?m)^\s*(?:- )?uses: (\S+)", workflow)
        for ref in uses:
            self.assertRegex(ref, r"^[\w.-]+/[\w./-]+@[0-9a-f]{40}$")
        actions = {ref.split("@")[0] for ref in uses}
        self.assertLessEqual(
            {"actions/create-github-app-token", "actions/checkout"}, actions
        )
        self.assertIn('app-id: "5562183"', workflow)
        self.assertIn("secrets.BACKUP_APP_PRIVATE_KEY", workflow)
        self.assertIn(
            "if: github.repository == 'developing-today/code' && github.ref == 'refs/heads/main'",
            workflow,
        )
        self.assertIn("owner: developing-today", workflow)
        self.assertIn("permission-contents: write", workflow)
        self.assertIn("permission-workflows: write", workflow)
        self.assertIn("permission-actions: write", workflow)
        for repo in (
            "code-mirror",
            "fleet-mirror",
            "openchamber-mirror",
            "opencode-mirror",
        ):
            self.assertRegex(workflow, rf"(?m)^\s+{re.escape(repo)}$")
        self.assertIn("contents: read", workflow)
        self.assertIn("gh auth setup-git", workflow)
        self.assertIn("hosted_seed_fleet.py --root", workflow)
        self.assertIn("plain_mirror_all.py --root", workflow)
        self.assertIn("python3 infra/github-backup/bin/hosted_seed_fleet.py", workflow)
        self.assertIn("python3 infra/github-backup/bin/plain_mirror_all.py", workflow)
        self.assertNotIn("python3 -I infra/github-backup/bin/", workflow)
        self.assertIn(
            "RCLONE_CONFIG_R2BAK_ACCESS_KEY_ID: ${{ secrets.R2_ACCESS_KEY_ID }}",
            workflow,
        )
        self.assertIn(
            "RCLONE_CONFIG_R2BAK_SECRET_ACCESS_KEY: ${{ secrets.R2_SECRET_ACCESS_KEY }}",
            workflow,
        )
        self.assertIn("Install rclone for R2 bundles", workflow)
        self.assertIn(
            "python3 infra/github-backup/bin/bundle_r2_all.py --bucket supabase-backups --root",
            workflow,
        )
        self.assertLess(
            workflow.index("plain_mirror_all.py --root"),
            workflow.index("bundle_r2_all.py --bucket supabase-backups"),
        )
        self.assertLess(
            workflow.index("bundle_r2_all.py --bucket supabase-backups"),
            workflow.index("rehost_publish_all.py --bucket fleet-git-rehost"),
        )
        self.assertLess(
            workflow.index("rehost_publish_all.py --bucket fleet-git-rehost"),
            workflow.index("verify_rehost_clones.py --root"),
        )
        self.assertLess(
            workflow.index("verify_rehost_clones.py --root"),
            workflow.index("Remove ephemeral backup root"),
        )
        self.assertIn(
            "python3 infra/github-backup/bin/rehost_publish_all.py --bucket fleet-git-rehost --root",
            workflow,
        )
        self.assertIn(
            "python3 infra/github-backup/bin/verify_rehost_clones.py --root",
            workflow,
        )
        self.assertIn("cancel-in-progress: false", workflow)

    def test_backup_token_can_enforce_mirror_actions_disabled(self):
        # Oracle: GitHub's repository Actions-permissions GET/PUT endpoints
        # require Administration read/write; plain_mirror.py checks and
        # disables Actions before pushing refs to a mirror. Since the
        # #15539 two-token split that capability lives in the separate
        # guard token, not the publish token.
        workflow = WORKFLOW.read_text()
        steps = re.split(r"(?m)^      - name: ", workflow)
        guard_step = next(
            step
            for step in steps
            if step.startswith("Create mirror-guard backup App token\n")
        )
        self.assertIn("permission-administration: write", guard_step)
        self.assertIn("permission-actions: write", guard_step)

    def test_two_token_split_publish_token_requests_only_granted_pair(self):
        # Oracle (#15539): the App installation grants contents + workflows
        # only; requesting actions/administration in the publish token made
        # token creation itself fail and blocked every publish leg. The
        # publish token therefore requests exactly the granted pair, the
        # guard token is fault-isolated (continue-on-error), and the
        # publish step receives the guard token as GH_GUARD_TOKEN.
        workflow = WORKFLOW.read_text()
        steps = re.split(r"(?m)^      - name: ", workflow)
        publish_token_step = next(
            step
            for step in steps
            if step.startswith("Create least-privilege backup App token\n")
        )
        self.assertIn("permission-contents: write", publish_token_step)
        self.assertIn("permission-workflows: write", publish_token_step)
        self.assertNotIn("permission-actions", publish_token_step)
        self.assertNotIn("permission-administration", publish_token_step)
        guard_step = next(
            step
            for step in steps
            if step.startswith("Create mirror-guard backup App token\n")
        )
        self.assertIn("continue-on-error: true", guard_step)
        self.assertIn("id: guard-token", guard_step)
        publish_step = next(
            step
            for step in steps
            if step.startswith("Publish and verify plain mirrors\n")
        )
        self.assertIn(
            "GH_GUARD_TOKEN: ${{ steps.guard-token.outputs.token }}", publish_step
        )
        self.assertLess(
            workflow.index("Create least-privilege backup App token"),
            workflow.index("Create mirror-guard backup App token"),
        )
        self.assertLess(
            workflow.index("Create mirror-guard backup App token"),
            workflow.index("Publish and verify plain mirrors"),
        )


if __name__ == "__main__":
    unittest.main()
