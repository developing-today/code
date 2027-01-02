#!/usr/bin/env python3
"""Drive throttling must stay bounded and never relax the read-back check."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "bin"))
import bundle_drive


def result(code=0, detail=""):
    return subprocess.CompletedProcess(["rclone"], code, "", detail)


THROTTLED = result(1, "googleapi: got HTTP response code 429 with body: <html>")
ARGS = ["copyto", "bundle", "gdrive:backups/content.bundle"]


class DriveRetryTests(unittest.TestCase):
    def test_throttle_recovers_on_the_same_copy_with_one_total_timeout(self):
        with (
            mock.patch.object(
                bundle_drive.subprocess, "run", side_effect=[THROTTLED, result()]
            ) as run,
            mock.patch.object(bundle_drive, "time") as clock,
            mock.patch.object(bundle_drive, "RUN_TIMEOUT_SECONDS", 240),
        ):
            clock.monotonic.side_effect = [0, 1, 2, 32]
            bundle_drive._run_rclone(ARGS)
        clock.sleep.assert_called_once_with(30)
        self.assertEqual(
            [c.args[0] for c in run.call_args_list], [["rclone", *ARGS]] * 2
        )
        self.assertEqual([c.kwargs["timeout"] for c in run.call_args_list], [239, 208])

    def test_retry_limit_or_deadline_fails_loudly(self):
        for timeout, attempts in [(600, 3), (25, 1)]:
            with (
                self.subTest(timeout=timeout),
                mock.patch.object(
                    bundle_drive.subprocess, "run", return_value=THROTTLED
                ) as run,
                mock.patch.object(bundle_drive, "time") as clock,
                mock.patch.object(bundle_drive, "RUN_TIMEOUT_SECONDS", timeout),
            ):
                clock.monotonic.return_value = 0
                with self.assertRaisesRegex(RuntimeError, "HTTP 429"):
                    bundle_drive._run_rclone(ARGS)
                self.assertEqual(run.call_count, attempts)
                self.assertEqual(clock.sleep.call_count, attempts - 1)

    def test_permanent_errors_and_non_status_numbers_are_not_retried(self):
        for detail in (
            "HTTP 403",
            "permission denied",
            "bundle 429 failed",
            "HTTP 4290",
        ):
            with (
                self.subTest(detail=detail),
                mock.patch.object(
                    bundle_drive.subprocess, "run", return_value=result(1, detail)
                ) as run,
                mock.patch.object(bundle_drive.time, "sleep") as sleep,
            ):
                with self.assertRaisesRegex(RuntimeError, detail):
                    bundle_drive._run_rclone(ARGS)
                run.assert_called_once()
                sleep.assert_not_called()

    def test_retried_readback_still_requires_the_exact_original_bytes(self):
        def create_bundle(_mirror, path):
            Path(path).write_bytes(b"verified bytes")
            return {"head": "a" * 40, "status": "verified"}

        def copy(command, **kwargs):
            _, verb, source, destination = command
            self.assertEqual(verb, "copyto")
            if source.startswith("gdrive:"):
                if run.call_count == 2:
                    return THROTTLED
                Path(destination).write_bytes(b"wrong bytes")
            return result()

        with (
            tempfile.TemporaryDirectory() as root,
            mock.patch.object(
                bundle_drive, "load_plan", return_value=([{"repo": "owner/repo"}], [])
            ),
            mock.patch.object(
                bundle_drive.bundle_cold, "create_bundle", side_effect=create_bundle
            ),
            mock.patch.object(bundle_drive.subprocess, "run", side_effect=copy) as run,
            mock.patch.object(bundle_drive.time, "sleep") as sleep,
        ):
            with self.assertRaisesRegex(RuntimeError, "SHA-256 does not match"):
                bundle_drive.upload_repo("owner/repo", root, "backups")
            sleep.assert_called_once_with(30)
            self.assertEqual(run.call_count, 3)
            self.assertEqual(
                list((Path(root) / "cold-bundles" / "owner").iterdir()), []
            )


if __name__ == "__main__":
    unittest.main()
