import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from metadata_durable_canary_guard import assess_canary

METADATA = {"id": "canary", "nested": {"b": 2, "a": 1}}


class MetadataDurableCanaryGuardTests(unittest.TestCase):
    def assess(self, **overrides):
        values = dict(
            health={"d1_bound": True, "metadata_durable": True, "rp_configured": True},
            schema_tables=["fleet_metadata", "fleet_backfill_runs"],
            canary_authorized=True,
            written_metadata=METADATA,
            d1_readback={"nested": {"a": 1, "b": 2}, "id": "canary"},
            fresh_worker_readback=METADATA,
            db_failure_preserves_healing=True,
        )
        values.update(overrides)
        return assess_canary(**values)

    def test_exact_canary_ready(self):
        self.assertEqual(self.assess()["status"], "ready")

    def test_rp_missing_blocks(self):
        result = self.assess(
            health={"d1_bound": True, "metadata_durable": True, "rp_configured": False}
        )
        self.assertIn("restricted_rp_not_configured", result["blockers"])

    def test_d1_not_bound_blocks(self):
        result = self.assess(
            health={"d1_bound": False, "metadata_durable": True, "rp_configured": True}
        )
        self.assertIn("d1_not_bound", result["blockers"])

    def test_missing_schema_blocks(self):
        result = self.assess(schema_tables=["fleet_metadata"])
        self.assertIn("missing_schema_table:fleet_backfill_runs", result["blockers"])

    def test_unauthorized_canary_blocks(self):
        self.assertIn(
            "canary_not_authorized", self.assess(canary_authorized=False)["blockers"]
        )

    def test_d1_mismatch_fails(self):
        result = self.assess(d1_readback={"id": "other"})
        self.assertEqual(result["status"], "failed")
        self.assertIn("d1_readback_mismatch", result["findings"])

    def test_fresh_worker_readback_required(self):
        self.assertIn(
            "fresh_worker_readback_missing",
            self.assess(fresh_worker_readback=None)["blockers"],
        )

    def test_enable_before_gate_fails(self):
        result = self.assess(canary_authorized=False, authenticated_create_enabled=True)
        self.assertIn(
            "authenticated_create_enabled_before_canary_gate", result["findings"]
        )


if __name__ == "__main__":
    unittest.main()
