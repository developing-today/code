#!/usr/bin/env python3
"""Hosted publisher failure isolation (#15515 slice).

Oracle: static wiring of the workflow file — the same oracle family as
test_hosted_publisher_workflow.py. Live runs 45811916838 and 45848318658
showed a failed R2/rehost leg skipping every later leg, so the run hid
independent evidence (rehost skipped after an R2 failure; live-clone
verification skipped after a rehost failure). Each publish/verify leg
must carry `if: always()` so it attempts its run even when an earlier
leg failed; the job still reports failure when any leg did (GitHub
marks the job failed if any non-continue-on-error step fails).

Run: python3 -I infra/github-backup/tests/test_hosted_publisher_failure_isolation.py
"""

import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[3]
WORKFLOW = ROOT / ".github/workflows/github-backup-hosted-publisher.yml"


class PublisherFailureIsolationTests(unittest.TestCase):
    def test_publish_and_verify_legs_run_even_after_an_earlier_leg_fails(self):
        workflow = WORKFLOW.read_text()
        steps = re.split(r"(?m)^      - name: ", workflow)
        for name in ("Publish verified rehost packs", "Verify live rehost clones"):
            with self.subTest(step=name):
                step = next(step for step in steps if step.startswith(name + "\n"))
                self.assertRegex(step, r"(?m)^        if: always\(\)$")

    def test_r2_upload_runs_after_mirror_failure_but_skips_missing_root(self):
        workflow = WORKFLOW.read_text()
        steps = re.split(r"(?m)^      - name: ", workflow)
        install = next(
            step for step in steps if step.startswith("Install rclone for R2 bundles\n")
        )
        upload = next(
            step for step in steps if step.startswith("Upload verified R2 bundles\n")
        )

        # Oracle: a plain-mirror failure is not a gate for this independent
        # leg when explicitly selected and the reconstructed root and rclone
        # are ready. Cancellation, a missing root, a failed install, and the
        # default Drive destination all prevent the retired R2 upload.
        self.assertIn("id: install-rclone", install)
        self.assertRegex(
            install,
            r"(?m)^        if: \$\{\{ !cancelled\(\) && steps\.root\.outputs\.path != '' \}\}$",
        )
        upload_condition = re.search(r"(?m)^        if: (.+)$", upload)
        self.assertIsNotNone(upload_condition)
        self.assertEqual(
            upload_condition.group(1),
            "${{ !cancelled() && steps.root.outputs.path != '' && steps.install-rclone.outcome == 'success' && (inputs.bundle_target == 'r2' || inputs.bundle_target == 'both') }}",
        )
        self.assertNotIn("steps.plain-mirror", upload_condition.group(1))

        # Truth-table examples for the asserted guard: an earlier mirror
        # failure does not matter when R2 is explicitly selected and the
        # root/install are ready; the scheduled/default Drive path skips R2.
        def upload_runs(*, cancelled, root, install_outcome, bundle_target):
            return (
                not cancelled
                and root != ""
                and install_outcome == "success"
                and bundle_target in {"r2", "both"}
            )

        self.assertTrue(
            upload_runs(
                cancelled=False,
                root="/tmp/backup",
                install_outcome="success",
                bundle_target="r2",
            )
        )
        self.assertTrue(
            upload_runs(
                cancelled=False,
                root="/tmp/backup",
                install_outcome="success",
                bundle_target="both",
            )
        )
        self.assertFalse(
            upload_runs(
                cancelled=False,
                root="/tmp/backup",
                install_outcome="success",
                bundle_target="drive",
            )
        )
        self.assertFalse(
            upload_runs(
                cancelled=False,
                root="",
                install_outcome="success",
                bundle_target="r2",
            )
        )
        self.assertFalse(
            upload_runs(
                cancelled=False,
                root="/tmp/backup",
                install_outcome="failure",
                bundle_target="r2",
            )
        )


if __name__ == "__main__":
    unittest.main()
