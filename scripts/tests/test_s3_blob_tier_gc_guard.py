import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from s3_blob_tier_gc_guard import validate_tier_plan, gc_candidates, MIN_GRACE_SECONDS

PLAN = {
    "tier1": "local-disk",
    "tier2": "s3-compatible",
    "key_scheme": "content-hash",
    "journal_hash_verified_replay": True,
    "verify_hash_on_read": True,
    "gc_grace_seconds": MIN_GRACE_SECONDS,
    "gc_reachability_source": "all-namespace-journals",
}
H = "a" * 64
H2 = "b" * 64


class T(unittest.TestCase):
    def test_plan_ok(self):
        self.assertEqual(validate_tier_plan(PLAN), [])

    def test_namespace_key_refused(self):
        self.assertTrue(validate_tier_plan(dict(PLAN, key_scheme="namespace/hash")))

    def test_serve_without_replay_refused(self):
        self.assertTrue(
            validate_tier_plan(dict(PLAN, serve_tier2_without_journal_replay=True))
        )

    def test_short_grace_refused(self):
        self.assertTrue(validate_tier_plan(dict(PLAN, gc_grace_seconds=60)))

    def test_collect_unreachable_after_grace(self):
        got, f = gc_candidates(
            [{"hash": H, "unreferenced_since": 0}], set(), True, MIN_GRACE_SECONDS
        )
        self.assertEqual(got, [H])
        self.assertEqual(f, [])

    def test_reachable_never_collected(self):
        got, _ = gc_candidates([{"hash": H, "unreferenced_since": 0}], {H}, True, 10**9)
        self.assertEqual(got, [])

    def test_incomplete_inventory_refuses(self):
        got, f = gc_candidates(
            [{"hash": H, "unreferenced_since": 0}], set(), False, 10**9
        )
        self.assertEqual(got, [])
        self.assertTrue(f)

    def test_young_and_unstamped_kept(self):
        got, f = gc_candidates(
            [{"hash": H, "unreferenced_since": MIN_GRACE_SECONDS}, {"hash": H2}],
            set(),
            True,
            MIN_GRACE_SECONDS,
        )
        self.assertEqual(got, [])
        self.assertTrue(f)


if __name__ == "__main__":
    unittest.main()
