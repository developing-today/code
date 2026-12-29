"""Offline contract checks; no R2/Drive credentials or network access."""

import hashlib
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, patch

import copy_cold_bundle_gaps as copy


class ColdBundleTests(unittest.TestCase):
    def test_acl_fails_closed(self):
        drive = copy.Drive("unused")
        drive.api = Mock()
        for acl in (
            {"permissions": []},
            {
                "permissions": [{"type": "user", "role": "owner", "id": "me"}],
                "nextPageToken": "more",
            },
            {"permissions": [{"type": "anyone", "role": "reader", "id": "other"}]},
            {"permissions": [{"type": "group", "role": "owner", "id": "me"}]},
            {"permissions": [{"type": "user", "role": "owner", "id": "other"}]},
        ):
            with self.subTest(acl=acl), self.assertRaises(copy.Abort):
                drive.api.return_value = acl
                drive.audience("folder", {"me"})
        drive.api.return_value = {
            "permissions": [{"type": "user", "role": "owner", "id": "me"}]
        }
        self.assertEqual(drive.audience("folder", {"me"}), {"me"})

    def test_wrong_or_matching_existing_file_never_writes(self):
        repo, head, sha, size = copy.KEYS[0]
        drive = Mock()
        drive.destination.return_value = ("folder", {"me"})
        drive.find.return_value = dict(id="object", size=size, sha256Checksum=sha)
        with patch.object(copy, "run") as run:
            copy.migrate(drive, repo, head, sha, size)
            drive.find.return_value["sha256Checksum"] = "wrong"
            with self.assertRaises(copy.Abort):
                copy.migrate(drive, repo, head, sha, size)
            run.assert_not_called()

    def test_copy_verifies_bundle_post_upload_acl_and_readback(self):
        repo, head, _, _ = copy.KEYS[0]
        data = b"fake opaque file"
        sha, size = hashlib.sha256(data).hexdigest(), len(data)
        drive = Mock()
        drive.destination.return_value = ("folder", {"me"})
        for readback in ((sha, size), ("bad", size)):
            drive.find.side_effect = (
                None,
                None,
                dict(id="object", size=size, sha256Checksum=sha),
            )
            commands = []

            def fake_run(args):
                commands.append(args)
                if args[2].startswith("r2bak:"):
                    Path(args[-1]).write_bytes(data)

            with (
                patch.object(copy, "run", side_effect=fake_run),
                patch.object(copy, "verify_bundle") as verify,
                patch.object(copy, "drive_digest", return_value=readback),
            ):
                if readback[0] == sha:
                    copy.migrate(drive, repo, head, sha, size)
                else:
                    with self.assertRaisesRegex(copy.Abort, "readback"):
                        copy.migrate(drive, repo, head, sha, size)
                verify.assert_called_once()
                self.assertIn("--immutable", commands[-1])
                self.assertEqual(
                    commands[-1][-3:-1], ["--drive-root-folder-id", "folder"]
                )
                drive.audience.assert_called_with("object", {"me"})

    def test_bundle_header_and_real_pack(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fixture = root / "source"
            bundle = root / "bundle"

            def git(*argv):
                return subprocess.check_output(
                    ["git", *argv], stderr=subprocess.DEVNULL
                ).strip()

            git("init", str(fixture))
            git(
                "-C",
                str(fixture),
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@invalid",
                "commit",
                "--no-gpg-sign",
                "--allow-empty",
                "-m",
                "fixture",
            )
            head = git("-C", str(fixture), "rev-parse", "HEAD").decode()
            git("-C", str(fixture), "bundle", "create", str(bundle), "--all")
            copy.verify_bundle(bundle, head, root / "verified.git")
            with self.assertRaisesRegex(copy.Abort, "HEAD"):
                copy.verify_bundle(bundle, "0" * 40, root / "wrong.git")
            bundle.write_bytes(bundle.read_bytes()[:-15])
            with self.assertRaises(copy.Abort):
                copy.verify_bundle(bundle, head, root / "broken.git")


if __name__ == "__main__":
    unittest.main()
