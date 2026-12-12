#!/usr/bin/env python3
"""One-shot R2-to-Drive replication tests.

Oracle: after a successful copy the Drive snapshot lineages must equal R2's
IDs; the fake runner records copy direction and makes source mutation visible.
"""

import importlib.util
import io
import itertools
import json
from pathlib import Path
import unittest
from unittest.mock import patch


SCRIPT = Path(__file__).with_name("turso_mesh_replicate_drive.py")
SPEC = importlib.util.spec_from_file_location("turso_mesh_replicate_drive", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(MODULE)

ENV = {
    "PATH": "/usr/bin",
    "TURSO_MESH_RESTIC_REPOSITORY": "r2",
    "TURSO_MESH_DRIVE_REPOSITORY": "drive",
    "TURSO_MESH_LAPTOP_REPOSITORY": "laptop",
    "TURSO_MESH_RESTIC_PASSWORD_ENV": "RESTIC_PASSWORD",
    "RESTIC_PASSWORD": "test-password",
}


class FakeRestic:
    def __init__(
        self,
        source=("a", "b"),
        drive=(),
        copy_returncode=0,
        copied=None,
        source_after_copy=None,
    ):
        self.source = set(source)
        self.drive = {snapshot_id: None for snapshot_id in drive}
        self.copy_returncode = copy_returncode
        self.copied = None if copied is None else set(copied)
        self.source_after_copy = (
            None if source_after_copy is None else set(source_after_copy)
        )
        self.calls = []

    def __call__(self, argv, **kwargs):
        self.calls.append((argv, kwargs))
        if argv[1] == "copy":
            if self.copy_returncode == 0:
                copied = self.source if self.copied is None else self.copied
                lineages = {
                    original or snapshot_id
                    for snapshot_id, original in self.drive.items()
                }
                self.drive.update(
                    {
                        f"drive-{snapshot_id}": snapshot_id
                        for snapshot_id in copied
                        if snapshot_id not in lineages
                    }
                )
                if self.source_after_copy is not None:
                    self.source = self.source_after_copy
            return type(
                "Result",
                (),
                {"returncode": self.copy_returncode, "stdout": "", "stderr": ""},
            )()
        if argv[1] == "snapshots":
            repository = argv[argv.index("--repo") + 1]
            snapshots = (
                [{"id": snapshot_id} for snapshot_id in sorted(self.source)]
                if repository in ("r2", "r2-canonical")
                else [
                    {"id": snapshot_id, **({"original": original} if original else {})}
                    for snapshot_id, original in sorted(self.drive.items())
                ]
            )
            return type(
                "Result",
                (),
                {
                    "returncode": 0,
                    "stdout": json.dumps(snapshots),
                    "stderr": "",
                },
            )()
        return type(
            "Result",
            (),
            {"returncode": 2, "stdout": "", "stderr": "unexpected command"},
        )()


def run(fake, environ=None, argv=()):
    out = io.StringIO()
    err = io.StringIO()
    with patch.object(MODULE.shutil, "which", return_value="/usr/bin/restic"):
        result = MODULE.main(
            argv=list(argv),
            environ=ENV if environ is None else environ,
            runner=fake,
            out=out,
            err=err,
        )
    return result, out.getvalue(), err.getvalue()


def assert_no_maintenance(test, fake):
    verbs = [argv[1] for argv, _kwargs in fake.calls]
    test.assertNotIn("forget", verbs)
    test.assertNotIn("prune", verbs)


class DriveReplicationTests(unittest.TestCase):
    def test_copy_then_verify_exact_snapshot_lineages(self):
        fake = FakeRestic()
        result, output, error = run(fake)
        self.assertEqual(result, 0, error)
        self.assertEqual(
            json.loads(output),
            {"status": "copied", "source": "r2", "target": "drive", "snapshots": 2},
        )
        self.assertEqual(
            fake.calls[1][0][1:], ["copy", "--from-repo", "r2", "--repo", "drive"]
        )
        self.assertEqual(fake.source, {"a", "b"})
        self.assertEqual(
            {original or snapshot_id for snapshot_id, original in fake.drive.items()},
            fake.source,
        )
        for _argv, kwargs in fake.calls:
            self.assertEqual(kwargs["env"]["RESTIC_PASSWORD"], "test-password")
            self.assertEqual(kwargs["env"]["RESTIC_FROM_PASSWORD"], "test-password")
        self.assertNotIn("test-password", output + error)
        assert_no_maintenance(self, fake)

    def test_copy_failure_names_drive_and_preserves_r2(self):
        fake = FakeRestic(source=("a", "b"), drive=("old",), copy_returncode=1)
        original_source = set(fake.source)
        result, output, error = run(fake)
        self.assertEqual(result, 1)
        self.assertEqual(output, "")
        self.assertIn("drive", error)
        self.assertEqual(fake.source, original_source)
        self.assertEqual(
            [argv[1] for argv, _kwargs in fake.calls], ["snapshots", "copy"]
        )
        assert_no_maintenance(self, fake)

    def test_copy_does_not_prune_extra_drive_snapshot_ids(self):
        fake = FakeRestic(source=("a", "b"), drive=("extra",), copied=("a", "b"))
        result, output, error = run(fake)
        self.assertEqual(result, 1)
        self.assertEqual(output, "")
        self.assertIn("drive", error)
        self.assertIn("extra snapshot lineage IDs ['extra']", error)
        self.assertEqual(
            {original or snapshot_id for snapshot_id, original in fake.drive.items()},
            {"a", "b", "extra"},
        )
        self.assertEqual(fake.source, {"a", "b"})
        assert_no_maintenance(self, fake)

    def test_source_change_during_copy_is_reported_as_r2_failure(self):
        fake = FakeRestic(source=("a",), source_after_copy=("a", "new"))
        result, output, error = run(fake)
        self.assertEqual(result, 1)
        self.assertEqual(output, "")
        self.assertIn("r2", error)
        self.assertIn("source snapshot set changed", error)
        assert_no_maintenance(self, fake)

    def test_snapshot_set_oracle_for_all_small_source_and_drive_sets(self):
        universe = ("a", "b", "c")
        subsets = [
            {value for value, present in zip(universe, bits) if present}
            for bits in itertools.product((False, True), repeat=len(universe))
        ]
        for source in subsets:
            for drive in subsets:
                with self.subTest(source=source, drive=drive):
                    fake = FakeRestic(source=source, drive=drive)
                    result, _output, _error = run(fake)
                    self.assertEqual(result == 0, drive <= source)
                    self.assertEqual(fake.source, source)
                    self.assertEqual(
                        {
                            original or snapshot_id
                            for snapshot_id, original in fake.drive.items()
                        },
                        drive | source,
                    )
                    assert_no_maintenance(self, fake)

    def test_environment_is_validated_before_restic_runs(self):
        fake = FakeRestic()
        invalid = dict(ENV)
        invalid.pop("TURSO_MESH_DRIVE_REPOSITORY")
        with patch.object(
            MODULE.shutil, "which", side_effect=AssertionError("restic lookup")
        ):
            out = io.StringIO()
            err = io.StringIO()
            result = MODULE.main(
                argv=[], environ=invalid, runner=fake, out=out, err=err
            )
        self.assertEqual(result, 1)
        self.assertEqual(out.getvalue(), "")
        self.assertIn("TURSO_MESH_DRIVE_REPOSITORY", err.getvalue())
        self.assertEqual(fake.calls, [])

    def test_drive_alias_of_laptop_is_rejected_before_restic_runs(self):
        fake = FakeRestic()
        invalid = dict(ENV, TURSO_MESH_DRIVE_REPOSITORY="laptop")
        with patch.object(
            MODULE.shutil, "which", side_effect=AssertionError("restic lookup")
        ):
            out = io.StringIO()
            err = io.StringIO()
            result = MODULE.main(
                argv=[], environ=invalid, runner=fake, out=out, err=err
            )
        self.assertEqual(result, 1)
        self.assertEqual(out.getvalue(), "")
        self.assertIn("Drive and laptop repositories must be distinct", err.getvalue())
        self.assertEqual(fake.calls, [])

    def test_unknown_argument_is_rejected_before_restic_runs(self):
        fake = FakeRestic()
        with patch.object(
            MODULE.shutil, "which", side_effect=AssertionError("restic lookup")
        ):
            with self.assertRaises(SystemExit) as error:
                MODULE.main(argv=["--typo"], environ=ENV, runner=fake)
        self.assertEqual(error.exception.code, 2)
        self.assertEqual(fake.calls, [])


if __name__ == "__main__":
    unittest.main()
