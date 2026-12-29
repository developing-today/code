"""Fixture tests for the exact config-only Restic migration."""

import argparse
import contextlib
import importlib.util
import io
from pathlib import Path
import unittest
from unittest.mock import patch

PATH = Path(__file__).resolve().parents[1] / "muse" / "hatch_config_drive_delta.py"
SPEC = importlib.util.spec_from_file_location("delta", PATH)
delta = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(delta)


class DeltaTest(unittest.TestCase):
    def setUp(self):
        self.sid = "a" * 64
        self.snapshot = {
            "id": self.sid,
            "tree": "b" * 64,
            "time": "2026-12-27T09:37:00Z",
            "paths": [delta.SNAPSHOT_PATH],
        }
        self.history = {
            **self.snapshot,
            "id": "c" * 64,
            "time": "2026-12-24T09:00:00Z",
        }
        self.drive = [self.history]
        self.calls = []
        self.size = 17
        self.args = argparse.Namespace(
            source_repo_id="d" * 64,
            target_repo_id="d" * 63 + "1",
            snapshot=[self.sid],
            execute=False,
        )
        patcher = patch.object(delta, "restic", self.restic)
        patcher.start()
        self.addCleanup(patcher.stop)
        env = {
            "RESTIC_PASSWORD": "drive-password",
            "RESTIC_FROM_PASSWORD": "r2-password",
            "AWS_ACCESS_KEY_ID": "fixture",
            "AWS_SECRET_ACCESS_KEY": "fixture",
        }
        patcher = patch.dict(delta.os.environ, env)
        patcher.start()
        self.addCleanup(patcher.stop)

    def restic(self, repo, env, verb, *argv, parse=True):
        self.calls.append((repo, verb, argv))
        if repo == delta.SOURCE:
            self.assertEqual(env["RESTIC_PASSWORD"], "r2-password")
        else:
            self.assertEqual(repo, delta.TARGET)
            self.assertEqual(env["RESTIC_PASSWORD"], "drive-password")
        if (verb, argv) == ("cat", ("config",)):
            return {"id": "d" * 64 if repo == delta.SOURCE else "d" * 63 + "1"}
        if verb == "snapshots":
            return [self.snapshot] if repo == delta.SOURCE else self.drive
        if verb == "stats":
            return {"total_size": self.size}
        if verb == "copy":
            self.assertFalse(parse)
            self.assertEqual(argv, ("--from-repo", delta.SOURCE, self.sid))
            self.drive.append({**self.snapshot, "id": "e" * 64, "original": self.sid})
            return None
        if verb == "cat" and argv == ("blob", self.snapshot["tree"]):
            return {"nodes": [{}]}
        raise AssertionError((repo, verb, argv))

    def test_plan_does_not_copy(self):
        delta.checked_copy(self.args)
        self.assertFalse(any(call[1] == "copy" for call in self.calls))

    def test_execute_copies_only_missing_and_is_idempotent(self):
        self.args.execute = True
        with contextlib.redirect_stdout(io.StringIO()) as log:
            delta.checked_copy(self.args)
            delta.checked_copy(self.args)
        self.assertEqual(log.getvalue().count("HATCH_CONFIG_DRIVE_DELTA_VERIFIED"), 2)
        self.assertEqual(sum(call[1] == "copy" for call in self.calls), 1)
        self.assertIn(self.history, self.drive)

    def test_cap_and_wrong_paths_refused_before_copy(self):
        self.args.execute = True
        self.size = delta.MAX_RESTORE_BYTES + 1
        with self.assertRaisesRegex(delta.Refusal, "cap"):
            delta.checked_copy(self.args)
        self.snapshot["paths"].append("/home/hatch/tools")
        with self.assertRaisesRegex(delta.Refusal, "scope"):
            delta.checked_copy(self.args)
        self.assertFalse(any(call[1] == "copy" for call in self.calls))


class LocalResticFixture(unittest.TestCase):
    def test_copy_reencrypts_and_restores_without_removing_prior_history(self):
        import os
        import shutil
        import tempfile

        if not shutil.which("restic"):
            self.skipTest("restic binary unavailable")
        with tempfile.TemporaryDirectory() as root:
            root = Path(root)
            config = root / ".config"
            config.mkdir()
            fixture = config / "fixture.txt"
            fixture.write_text("prior Drive data")
            source, target = str(root / "source"), str(root / "target")
            env = {
                "RESTIC_PASSWORD": "drive-password",
                "RESTIC_FROM_PASSWORD": "r2-password",
                "AWS_ACCESS_KEY_ID": "fixture",
                "AWS_SECRET_ACCESS_KEY": "fixture",
            }
            with (
                patch.dict(os.environ, env),
                patch.object(delta, "SOURCE", source),
                patch.object(delta, "TARGET", target),
                patch.object(delta, "SNAPSHOT_PATH", str(config)),
            ):
                re, de = (
                    os.environ | {"RESTIC_PASSWORD": "r2-password"},
                    os.environ.copy(),
                )
                delta.restic(source, re, "init", parse=False)
                delta.restic(target, de, "init", parse=False)
                delta.restic(target, de, "backup", str(config), parse=False)
                history = delta.snapshot_rows(target, de)[0]["id"]
                fixture.write_text("new source-only data")
                delta.restic(source, re, "backup", str(config), parse=False)
                missing = delta.snapshot_rows(source, re)[0]
                args = argparse.Namespace(
                    source_repo_id=delta.restic(source, re, "cat", "config")["id"],
                    target_repo_id=delta.restic(target, de, "cat", "config")["id"],
                    snapshot=[missing["id"]],
                    execute=True,
                )
                delta.checked_copy(args)
                rows = delta.snapshot_rows(target, de)
                self.assertIn(history, {x["id"] for x in rows})
                copied = next(x for x in rows if x.get("original") == missing["id"])
                scratch = root / "restore"
                delta.restic(
                    target,
                    de,
                    "restore",
                    copied["id"],
                    "--target",
                    str(scratch),
                    parse=False,
                )
                restored = scratch / fixture.relative_to(fixture.anchor)
                self.assertEqual(restored.read_text(), "new source-only data")
