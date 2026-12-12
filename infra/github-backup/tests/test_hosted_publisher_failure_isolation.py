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
            step
            for step in steps
            if step.startswith("Install rclone for R2 bundles\n")
        )
        upload = next(
            step for step in steps if step.startswith("Upload verified R2 bundles\n")
        )

        # Oracle: a plain-mirror failure is not a gate for this independent
        # leg when the reconstructed root and rclone are ready. Cancellation,
        # a missing root, or a failed install still prevents the upload.
        self.assertIn("id: install-rclone", install)
        self.assertRegex(
            install,
            r"(?m)^        if: \$\{\{ !cancelled\(\) && steps\.root\.outputs\.path != '' \}\}$",
        )
        upload_condition = re.search(r"(?m)^        if: (.+)$", upload)
        self.assertIsNotNone(upload_condition)
        self.assertEqual(
            upload_condition.group(1),
            "${{ !cancelled() && steps.root.outputs.path != '' && steps.install-rclone.outcome == 'success' }}",
        )
        self.assertNotIn("steps.plain-mirror", upload_condition.group(1))

        # Truth-table examples for the asserted guard: an earlier mirror
        # failure does not matter when root/install are ready; an empty root
        # does matter and skips upload.
        def upload_runs(*, cancelled, root, install_outcome):
            return (
                not cancelled
                and root != ""
                and install_outcome == "success"
            )

        self.assertTrue(
            upload_runs(cancelled=False, root="/tmp/backup", install_outcome="success")
        )
        self.assertFalse(
            upload_runs(cancelled=False, root="", install_outcome="success")
        )
        self.assertFalse(
            upload_runs(
                cancelled=False, root="/tmp/backup", install_outcome="failure"
            )
        )


if __name__ == "__main__":
    unittest.main()
