import os
import sys
import unittest
from datetime import date

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cargo_auditable_gate import (  # noqa: E402
    check_build_command,
    gate_decision,
    validate_inventory,
)

GOOD_PKG = {
    "name": "serde",
    "version": "1.0.219",
    "source": "registry",
    "checksum": "b" * 64,
}
CRITICAL = [{"id": "RUSTSEC-2026-0001", "severity": "critical"}]


class TestBuildCommand(unittest.TestCase):
    def test_good_command(self):
        self.assertEqual(
            check_build_command(
                ["cargo", "auditable", "build", "--release", "--locked"]
            ),
            [],
        )

    def test_plain_build_flagged(self):
        f = check_build_command(["cargo", "build", "--release", "--locked"])
        self.assertTrue(any("auditable" in x for x in f), f)

    def test_missing_locked_flagged(self):
        f = check_build_command(["cargo", "auditable", "build", "--release"])
        self.assertTrue(any("--locked" in x for x in f), f)


class TestInventory(unittest.TestCase):
    def test_good_inventory(self):
        self.assertEqual(validate_inventory({"packages": [GOOD_PKG]}), [])

    def test_empty_inventory_means_not_auditable(self):
        self.assertTrue(validate_inventory({"packages": []}))
        self.assertTrue(validate_inventory({}))

    def test_bad_checksum_and_missing_fields(self):
        f = validate_inventory({"packages": [{"name": "x", "checksum": "not-hex"}]})
        self.assertEqual(len(f), 3, f)


class TestGate(unittest.TestCase):
    def test_no_blocking_findings_publishes(self):
        d = gate_decision([{"id": "RUSTSEC-1", "severity": "low"}])
        self.assertTrue(d["publish"])

    def test_critical_blocks(self):
        d = gate_decision(CRITICAL)
        self.assertFalse(d["publish"])
        self.assertEqual(d["blocking"], ["RUSTSEC-2026-0001"])

    def test_documented_override_publishes(self):
        d = gate_decision(
            CRITICAL,
            {"approver": "drewry", "reason": "unreachable", "expires": "2027-01-01"},
            today=date(2026, 12, 24),
        )
        self.assertTrue(d["publish"], d)

    def test_expired_or_undocumented_override_blocks(self):
        expired = gate_decision(
            CRITICAL,
            {"approver": "d", "reason": "r", "expires": "2026-01-01"},
            today=date(2026, 12, 24),
        )
        self.assertFalse(expired["publish"])
        undocumented = gate_decision(CRITICAL, {"approver": "d"})
        self.assertFalse(undocumented["publish"])


if __name__ == "__main__":
    unittest.main()
