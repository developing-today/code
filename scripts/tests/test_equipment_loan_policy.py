import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import equipment_loan_policy as el


class EquipmentLoanTest(unittest.TestCase):
    def setUp(self):
        self.d = el.LoanDesk()
        self.d.add_item("DRILL-01", "Drill")
        self.d.add_item("SAW-01", "Saw")

    def test_tag_grants_no_authority(self):
        r = self.d.checkout("DRILL-01", "alice", "2026-12-28", "e1", via="nfc")
        self.assertEqual(r["refusal"], "tag-grants-no-authority")

    def test_duplicate_scan_one_loan(self):
        self.assertTrue(
            self.d.checkout("DRILL-01", "alice", "d", "e1", via="qr", authorized=True)[
                "ok"
            ]
        )
        r = self.d.checkout(
            "DRILL-01", "alice", "d", "e1", via="typed", authorized=True
        )
        self.assertTrue(r["duplicate"])
        self.assertEqual(len(self.d.loans), 1)

    def test_offline_conflict_before_second_holder(self):
        v = self.d.versions["DRILL-01"]
        self.d.checkout("DRILL-01", "alice", "d", "e1", authorized=True, base_version=v)
        r = self.d.checkout(
            "DRILL-01", "bob", "d", "e2", authorized=True, base_version=v
        )
        self.assertEqual(r["refusal"], "offline-conflict")
        self.assertEqual(self.d.loans["DRILL-01"].borrower, "alice")

    def test_return_from_second_surface_idempotent(self):
        self.d.checkout("DRILL-01", "alice", "d", "e1", via="qr", authorized=True)
        self.assertTrue(self.d.return_item("DRILL-01", "r1", authorized=True)["ok"])
        self.assertTrue(
            self.d.return_item("DRILL-01", "r1", authorized=True)["duplicate"]
        )
        self.assertTrue(self.d.public_glance()[0]["available"])

    def test_retry_after_restore(self):
        self.d.checkout("DRILL-01", "alice", "d", "e1", authorized=True)
        restored = el.LoanDesk.restore(self.d.snapshot())
        r = restored.checkout("DRILL-01", "alice", "d", "e1", authorized=True)
        self.assertTrue(r["duplicate"])
        self.assertEqual(len(restored.loans), 1)

    def test_snapshot_detaches_historical_loan_from_later_returns(self):
        self.d.checkout("DRILL-01", "alice", "d", "e1", authorized=True)
        snapshot = self.d.snapshot()
        snapshot["loans"]["DRILL-01"]["borrower"] = "edited export"
        self.assertEqual(self.d.loans["DRILL-01"].borrower, "alice")
        historical = self.d.snapshot()
        self.d.return_item("DRILL-01", "r1", authorized=True)
        self.assertFalse(historical["loans"]["DRILL-01"]["returned"])
        restored = el.LoanDesk.restore(historical)
        self.assertFalse(restored.public_glance()[0]["available"])
        self.assertTrue(restored.return_item("DRILL-01", "r1", authorized=True)["ok"])
        self.assertTrue(restored.public_glance()[0]["available"])
        self.assertFalse(historical["loans"]["DRILL-01"]["returned"])

    def test_delayed_return_cannot_return_rechecked_out_item(self):
        first = self.d.checkout("DRILL-01", "alice", "d", "e1", authorized=True)
        version = first["version"]
        self.assertTrue(
            self.d.return_item("DRILL-01", "r1", authorized=True, base_version=version)[
                "ok"
            ]
        )
        second = self.d.checkout("DRILL-01", "bob", "d2", "e2", authorized=True)
        restored = el.LoanDesk.restore(self.d.snapshot())
        stale = restored.return_item(
            "DRILL-01", "delayed-r", authorized=True, base_version=version
        )
        self.assertEqual(stale["refusal"], "offline-conflict")
        self.assertEqual(restored.loans["DRILL-01"].borrower, "bob")
        self.assertFalse(restored.loans["DRILL-01"].returned)
        self.assertNotIn("delayed-r", restored.seen_events)
        self.assertTrue(
            restored.return_item(
                "DRILL-01", "r1", authorized=True, base_version=version
            )["duplicate"]
        )
        self.assertEqual(restored.versions["DRILL-01"], second["version"])
        self.assertTrue(
            restored.return_item(
                "DRILL-01", "r2", authorized=True, base_version=second["version"]
            )["ok"]
        )
        self.assertTrue(restored.public_glance()[0]["available"])

    def test_csv_omits_borrower_unless_requested(self):
        self.d.checkout(
            "DRILL-01", "alice-private", "2026-12-28", "e1", authorized=True
        )
        self.assertNotIn("alice-private", self.d.export_csv())
        self.assertIn("alice-private", self.d.export_csv(include_private=True))

    def test_public_glance_availability_only(self):
        self.d.checkout("DRILL-01", "alice", "2026-12-28", "e1", authorized=True)
        glance = self.d.public_glance()
        self.assertEqual(set(glance[0]), {"item", "name", "available"})
        self.assertFalse(glance[0]["available"])


if __name__ == "__main__":
    unittest.main()
