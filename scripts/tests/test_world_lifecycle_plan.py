import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from world_lifecycle_plan import (
    deletion_race_decision,
    migration_retry,
    name_reuse_decision,
    plan_tombstone,
    validate_migration,
)


def state(**overrides):
    base = {
        "migration_id": "mig-1",
        "source_world_id": "world-old",
        "target_world_id": "world-new",
        "phase": "imported_unverified",
        "source_authoritative": True,
        "source_serving": True,
        "target_serving": False,
        "import_verified": False,
        "discovery_switched": False,
    }
    base.update(overrides)
    return base


class WorldLifecyclePlanTest(unittest.TestCase):
    def test_tombstone_is_idempotent(self):
        plan = plan_tombstone({"world_id": "w1", "tombstoned": True})
        self.assertEqual(plan["actions"], [])
        self.assertTrue(plan["idempotent"])

    def test_tombstone_preserves_referenced_blobs(self):
        plan = plan_tombstone(
            {
                "world_id": "w1",
                "blob_ids": ["a", "b", "c"],
                "referenced_blob_ids": ["b"],
            }
        )
        self.assertEqual(plan["retain_blob_ids"], ["b"])
        self.assertEqual(plan["reclaimable_blob_ids"], ["a", "c"])
        self.assertIn("fence_writers", plan["actions"])

    def test_interrupted_migration_keeps_source_authoritative(self):
        self.assertEqual(validate_migration(state()), [])
        retry = migration_retry(state(), migration_id="mig-1")
        self.assertTrue(retry["allowed"])
        self.assertEqual(retry["next_action"], "verify_import")
        self.assertTrue(retry["source_authoritative"])

    def test_target_serving_before_verification_refused(self):
        findings = validate_migration(state(target_serving=True, source_serving=False))
        self.assertTrue(any("non-serving" in item for item in findings))

    def test_dual_homing_and_same_id_refused(self):
        findings = validate_migration(state(target_serving=True))
        self.assertTrue(any("dual-homing" in item for item in findings))
        findings = validate_migration(state(target_world_id="world-old"))
        self.assertTrue(any("new world ID" in item for item in findings))

    def test_source_tombstone_requires_discovery_switch(self):
        findings = validate_migration(
            state(
                phase="source_tombstoned",
                import_verified=True,
                source_authoritative=False,
                source_serving=False,
                target_serving=True,
                discovery_switched=False,
            )
        )
        self.assertTrue(any("discovery" in item for item in findings))

    def test_name_reuse_and_deletion_race(self):
        tombstone = {"world_id": "old", "tombstoned": True}
        self.assertTrue(name_reuse_decision(tombstone, {"world_id": "new"})["allowed"])
        self.assertFalse(
            name_reuse_decision(tombstone, {"world_id": "new", "memberships": ["u1"]})[
                "allowed"
            ]
        )
        race = deletion_race_decision(live_reference_count=1, import_in_progress=False)
        self.assertTrue(race["preserve_referenced_blobs"])
        self.assertFalse(race["reclaim_blobs_now"])


if __name__ == "__main__":
    unittest.main()
