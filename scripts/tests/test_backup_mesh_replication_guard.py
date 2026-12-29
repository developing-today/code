import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from backup_mesh_replication_guard import ReplicationLeg, validate


def legs(**kw):
    return [
        ReplicationLeg("l1", target="laptop", **kw),
        ReplicationLeg("l2", target="drive", **kw),
    ]


class T(unittest.TestCase):
    def test_sound_mesh(self):
        self.assertEqual(validate(legs()), [])

    def test_incomplete_mesh(self):
        self.assertTrue(validate([ReplicationLeg("l1", target="laptop")]))
        self.assertTrue(validate([ReplicationLeg("l2", target="drive")]))

    def test_unknown_store(self):
        self.assertTrue(validate(legs() + [ReplicationLeg("l3", source="tape")]))

    def test_same_store_refused(self):
        self.assertTrue(
            validate(
                [ReplicationLeg("l1", source="r2", target="r2", forget_prune_order=0)]
                + legs()
            )
        )

    def test_after_ingest_never_blocks(self):
        self.assertTrue(validate(legs(runs_after_ingest=False)))
        self.assertTrue(validate(legs(failure_blocks_ingest=True)))
        self.assertTrue(validate(legs(failure_named_in_record=False)))

    def test_retention_identical(self):
        self.assertTrue(validate(legs(retention=(7, 8, 6))))
        self.assertEqual(validate(legs(retention=(7, 8, 12))), [])

    def test_forget_prune_r2_first(self):
        self.assertTrue(validate(legs(forget_prune_order=0)))

    def test_registry_and_secrets(self):
        self.assertTrue(validate(legs(schedule_registry_row=False)))
        self.assertTrue(validate(legs(secrets_by_name_only=False)))


if __name__ == "__main__":
    unittest.main()
