import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from migration_backfill_rollback_guard import GOOD, validate


class T(unittest.TestCase):
    def bad(self, mut):
        r = copy.deepcopy(GOOD)
        mut(r)
        self.assertTrue(validate(r), r)

    def test_good(self):
        self.assertEqual(validate(GOOD), [])

    def test_not_additive(self):
        self.bad(lambda r: r.update(additive_only=False))

    def test_no_dual_read(self):
        self.bad(lambda r: r.update(dual_read=False))

    def test_not_idempotent(self):
        self.bad(lambda r: r.update(backfill_idempotent=False))

    def test_not_resumable(self):
        self.bad(lambda r: r.update(backfill_resumable=False))

    def test_count_mismatch(self):
        self.bad(lambda r: r.update(target_count=999))

    def test_no_checksum(self):
        self.bad(lambda r: r.update(checksum_parity=False))

    def test_rollback_unrehearsed(self):
        self.bad(lambda r: r.update(rollback_rehearsed=False))

    def test_remote_uncovered(self):
        self.bad(lambda r: r.update(rollback_covers_remote_effects=False))

    def test_early_drop(self):
        self.bad(lambda r: r.update(destructive_drop=True, soak_days=1))


if __name__ == "__main__":
    unittest.main()
