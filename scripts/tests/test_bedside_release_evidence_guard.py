import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_release_evidence_guard import ReleaseEvidence, validate


def rel(**kw):
    base = dict(release_id="r1")
    base.update(kw)
    return ReleaseEvidence(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([rel()]), [])

    def test_isolation_and_native_cf(self):
        self.assertTrue(validate([rel(backend_isolated=False)]))
        self.assertTrue(validate([rel(deploy_tool="wrangler")]))

    def test_no_dual_write_separate_inventories(self):
        self.assertTrue(validate([rel(dual_write_promised=True)]))
        self.assertTrue(validate([rel(inventories_separate=False)]))

    def test_rehearsed_restore_preserves(self):
        self.assertTrue(validate([rel(migration_rehearsed=False)]))
        self.assertTrue(validate([rel(restore_preserves=("ids",))]))

    def test_unauthorized_and_retry(self):
        self.assertTrue(validate([rel(unauthorized_direct_fails=False)]))
        self.assertTrue(validate([rel(retry_duplicates_write=True)]))

    def test_compat_and_rollback(self):
        self.assertTrue(validate([rel(client_compat_bounded=False)]))
        self.assertTrue(validate([rel(rollback_overwrites_newer=True)]))

    def test_private_no_atlas_matrix(self):
        self.assertTrue(validate([rel(public_access=True)]))
        self.assertTrue(validate([rel(atlas_ingestion=True)]))
        self.assertTrue(validate([rel(ba_matrix_complete=False)]))

    def test_claim_and_receipts(self):
        self.assertTrue(
            validate([rel(all_feature_claim=True, external_gates_blocked=True)])
        )
        self.assertEqual(validate([rel(all_feature_claim=True)]), [])
        self.assertTrue(validate([rel(deploy_receipt="pr-1")]))
        self.assertTrue(validate([rel(app_pr_receipt=" ")]))


if __name__ == "__main__":
    unittest.main()
