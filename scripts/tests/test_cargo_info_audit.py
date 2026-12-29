"""Offline cargo info audit tests (#25941)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "cargo_info_audit.py"
spec = importlib.util.spec_from_file_location("cargo_info_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class CargoInfoAuditTest(unittest.TestCase):
    def test_command_is_locked_and_offline(self):
        self.assertEqual(
            mod.audit_command("serde"),
            ["cargo", "info", "serde", "--locked", "--offline"],
        )

    def test_versioned_spec(self):
        self.assertEqual(mod.audit_command("serde", "1.0.219")[2], "serde@1.0.219")

    def test_bad_crate_and_version_rejected(self):
        with self.assertRaises(ValueError):
            mod.audit_command("serde; rm -rf /")
        with self.assertRaises(ValueError):
            mod.audit_command("serde", "latest")

    def test_lockfile_byte_identical_check(self):
        self.assertTrue(mod.verify_lock_unchanged(b"lock v1", b"lock v1"))
        self.assertFalse(mod.verify_lock_unchanged(b"lock v1", b"lock v2"))

    def test_msrv_compatibility(self):
        self.assertTrue(mod.msrv_compatible("1.80", "1.85.0"))
        self.assertTrue(mod.msrv_compatible(None, "1.85"))
        self.assertFalse(mod.msrv_compatible("1.90.0", "1.85"))

    def test_plan_documents_msrv_and_lock(self):
        plan = mod.plan_audit(["serde", "tokio"])
        self.assertEqual(len(plan["commands"]), 2)
        self.assertIn("MSRV", plan["msrv_note"])
        self.assertTrue(plan["lockfile_must_not_change"])
        with self.assertRaises(ValueError):
            mod.plan_audit([])


if __name__ == "__main__":
    unittest.main()
