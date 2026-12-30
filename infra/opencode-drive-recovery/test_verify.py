import datetime as dt
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import verify


class TestRecovery(unittest.TestCase):
    def test_oauth_fails_closed_for_writer_or_mixed_grant(self):
        env = {
            f"BACKUP_DRIVE_{k}": "fixture"
            for k in ("CLIENT_ID", "CLIENT_SECRET", "REFRESH_TOKEN")
        }
        for scope in (
            "",
            "https://www.googleapis.com/auth/drive",
            verify.SCOPE + " other",
        ):
            with (
                self.subTest(scope=scope),
                self.assertRaisesRegex(verify.Refuse, "read-only"),
            ):
                verify.readonly_access(env, lambda *args: {"scope": scope})
        result = verify.readonly_access(
            env,
            lambda *args: {
                "scope": verify.SCOPE,
                "access_token": "fixture",
                "expires_in": 900,
            },
        )
        self.assertNotIn("refresh_token", result)

    def check_path(self, child_acl=None, pinned="fixture-id-2", owner="private-owner"):
        def call(url, token):
            from urllib.parse import urlparse, parse_qs

            url = urlparse(url)
            if url.path.endswith("/permissions"):
                record = {"id": "private-owner", "type": "user", "role": "owner"}
                return (
                    {"permissions": child_acl or [record]}
                    if "fixture-id-2/" in url.path
                    else {"permissions": [record]}
                )
            q = parse_qs(url.query)["q"][0]
            i = next(
                i for i, part in enumerate(verify.FOLDERS) if f"name = '{part}'" in q
            )
            return {
                "files": [
                    {
                        "id": f"fixture-id-{i}",
                        "mimeType": "application/vnd.google-apps.folder",
                    }
                ]
            }

        return verify.drive_folder("fixture-token", pinned, owner, call)

    def test_drive_path_rejects_alias_wrong_owner_and_public_or_wider_acl(self):
        self.assertEqual(self.check_path(), "fixture-id-2")
        for args in (
            {"pinned": "fixture-wrong-id"},
            {"owner": "another-owner"},
            {"child_acl": [{"id": "zzz", "type": "anyone", "role": "reader"}]},
            {
                "child_acl": [
                    {"id": "private-owner", "type": "user", "role": "owner"},
                    {"id": "another-user", "type": "user", "role": "reader"},
                ]
            },
        ):
            with self.subTest(args=args), self.assertRaises(verify.Refuse):
                self.check_path(**args)

    def test_freshness_and_small_budget(self):
        now = dt.datetime.now(dt.timezone.utc)
        good = {
            "id": "a" * 64,
            "tags": [verify.TAG],
            "time": now.isoformat(),
            "paths": [verify.SMALL, verify.PRIMARY],
        }
        self.assertEqual(verify.snapshot_id([good], now), good["id"])
        with self.assertRaisesRegex(verify.Refuse, "not current"):
            verify.snapshot_id(
                [dict(good, time=(now - dt.timedelta(days=10)).isoformat())], now
            )
        with self.assertRaises(verify.Refuse):
            verify.sizes(
                [
                    json.dumps({"type": "file", "path": name, "size": 4096})
                    for name in (verify.PRIMARY, verify.SMALL)
                ],
                512,
            )

    def test_real_restic_and_rclone_on_ephemeral_fixture(self):
        # No cloud credentials, network target, or production backup access.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            scratch = root / "scratch"
            scratch.mkdir()
            source = root / "source"
            source.mkdir()
            primary = source / "opencode.db"
            primary.write_bytes(b"x" * 8192)
            small = source / "opencode-local.db"
            with sqlite3.connect(small) as db:
                db.execute("CREATE TABLE trial (value INTEGER)")
            repo = root / "local-restic"
            env = {
                "PATH": os.environ["PATH"],
                "HOME": tmp,
                "RESTIC_PASSWORD": "fixture-only",
                "RCLONE_CONFIG": "/dev/null",
                "RCLONE_CONFIG_RECOVERY_TYPE": "local",
            }
            for args in (
                ["init"],
                ["backup", "--tag", verify.TAG, str(primary), str(small)],
            ):
                subprocess.run(
                    ["restic", "-r", str(repo), *args],
                    check=True,
                    env=env,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
            cmd = [
                "restic",
                "--no-lock",
                "--no-cache",
                "-r",
                f"rclone:recovery:{repo}",
                "-o",
                "rclone.args=serve restic --stdio",
            ]
            with patch.multiple(verify, SMALL=str(small), PRIMARY=str(primary)):
                snapshots = verify.run(
                    cmd + ["snapshots", "--tag", verify.TAG, "--json"], env, scratch, 30
                )
                selected = verify.snapshot_id(
                    json.loads(snapshots.read_text()), dt.datetime.now(dt.timezone.utc)
                )
                listing = verify.run(
                    cmd + ["ls", "--json", selected, str(source)], env, scratch, 30
                )
                sizes = verify.sizes(listing.read_text().splitlines(), verify.MIB)
                self.assertEqual(sizes[str(small)], small.stat().st_size)
                verify.run(cmd + ["check"], env, scratch, 30)
                restored = scratch / "restored.db"
                verify.run(
                    cmd + ["dump", selected, str(small)],
                    env,
                    scratch,
                    30,
                    output=restored,
                    limit=verify.MIB,
                )
                verify.verify_sqlite(restored)
                with self.assertRaises(verify.Refuse):
                    verify.run(
                        cmd + ["dump", selected, str(small)],
                        env,
                        scratch,
                        30,
                        output=scratch / "refused.db",
                        limit=512,
                    )
            self.assertEqual(list((repo / "locks").iterdir()), [])


if __name__ == "__main__":
    unittest.main()
