"""Tests for k8s_volumesnapshotclass_lint (lane FW)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_volumesnapshotclass_lint.py"
spec = importlib.util.spec_from_file_location("k8s_volumesnapshotclass_lint", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


def cls(name, driver="ebs.csi.aws.com", policy="Delete", default=None, labels=None):
    meta = {"name": name}
    if default is not None:
        meta["annotations"] = {mod.DEFAULT_ANNOTATION: default}
    if labels:
        meta["labels"] = labels
    return {"metadata": meta, "driver": driver, "deletionPolicy": policy}


class VolumeSnapshotClassLintTest(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(
            mod.lint([cls("snap", default="true"), cls("backup-x", policy="Retain")]),
            [],
        )

    def test_two_defaults_same_driver(self):
        errors = mod.lint([cls("a", default="true"), cls("b", default="true")])
        self.assertTrue(any("multiple default" in e for e in errors))

    def test_defaults_different_drivers_ok(self):
        self.assertEqual(
            mod.lint(
                [
                    cls("a", default="true"),
                    cls("b", driver="pd.csi.storage.gke.io", default="true"),
                ]
            ),
            [],
        )

    def test_backup_must_retain(self):
        self.assertTrue(mod.lint([cls("nightly-backup", policy="Delete")]))
        self.assertTrue(
            mod.lint(
                [cls("snap", policy="Delete", labels={"purpose": "disaster-recovery"})]
            )
        )

    def test_invalid_policy(self):
        self.assertTrue(mod.lint([cls("a", policy="Keep")]))

    def test_missing_driver(self):
        bad = cls("a")
        del bad["driver"]
        self.assertTrue(mod.lint([bad]))

    def test_duplicate_name(self):
        self.assertTrue(mod.lint([cls("a"), cls("a", driver="other.csi.io")]))

    def test_invalid_default_annotation(self):
        self.assertTrue(mod.lint([cls("a", default="yes")]))


if __name__ == "__main__":
    unittest.main()
