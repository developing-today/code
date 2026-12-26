import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from secret_chunk_remediation_guard import check_plan

GOOD = {
    "chunks_inventoried": 638,
    "chunks_mapped": 638,
    "dry_run_first": True,
    "mapping_checksums": True,
    "destination_verified_before_visibility": True,
    "local_secret_embedder": True,
    "purged_internal_search": True,
    "purged_replicas": True,
    "purged_caches": True,
    "trace_safe_tombstones_only": True,
    "source_unavailable_on_failure": True,
    "post_run_absence_proven": True,
    "resume_and_audit_tests": True,
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_plan(GOOD), [])

    def test_unmapped(self):
        self.assertTrue(
            any("covers" in f for f in check_plan({**GOOD, "chunks_mapped": 600}))
        )

    def test_no_inventory(self):
        self.assertTrue(
            any("inventory" in f for f in check_plan({**GOOD, "chunks_inventoried": 0}))
        )

    def test_dry_run_writes(self):
        self.assertTrue(
            any("no-write" in f for f in check_plan({**GOOD, "dry_run_writes": True}))
        )

    def test_verify_before_visibility(self):
        self.assertTrue(
            any(
                "before visibility" in f
                for f in check_plan(
                    {**GOOD, "destination_verified_before_visibility": False}
                )
            )
        )

    def test_purge_surfaces(self):
        f = check_plan({**GOOD, "purged_replicas": False, "purged_caches": False})
        self.assertEqual(len([x for x in f if "removed from" in x]), 2)

    def test_no_fallback(self):
        self.assertTrue(
            any(
                "fall back" in f
                for f in check_plan({**GOOD, "fallback_to_internal_exposure": True})
            )
        )

    def test_no_silent_delete(self):
        self.assertTrue(
            any(
                "silently delete" in f
                for f in check_plan({**GOOD, "silent_deletion": True})
            )
        )


if __name__ == "__main__":
    unittest.main()
