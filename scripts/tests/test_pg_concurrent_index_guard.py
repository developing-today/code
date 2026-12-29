import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_concurrent_index_guard import validate, _good


def _stmt(**kw):
    base = {
        "kind": "create_index",
        "production": True,
        "concurrently": True,
        "in_transaction": False,
    }
    base.update(kw)
    return base


class PgConcurrentIndexGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_blocking_create_flagged(self):
        rec = dict(_good(), statements=[_stmt(concurrently=False)])
        self.assertTrue(validate(rec))

    def test_concurrently_in_transaction_flagged(self):
        rec = dict(_good(), statements=[_stmt(in_transaction=True)])
        self.assertTrue(validate(rec))

    def test_blocking_drop_flagged(self):
        rec = dict(_good(), statements=[_stmt(kind="drop_index", concurrently=False)])
        self.assertTrue(validate(rec))

    def test_blocking_reindex_flagged(self):
        rec = dict(
            _good(), statements=[_stmt(kind="reindex_index", concurrently=False)]
        )
        self.assertTrue(validate(rec))

    def test_missing_lock_timeout_flagged(self):
        self.assertTrue(validate(dict(_good(), lock_timeout_ms=None)))

    def test_invalid_without_recovery_flagged(self):
        self.assertTrue(validate(dict(_good(), invalid_index_recovery=None)))

    def test_unique_without_duplicate_check_flagged(self):
        rec = dict(_good(), unique_index=True, duplicate_check_first=False)
        self.assertTrue(validate(rec))


if __name__ == "__main__":
    unittest.main()
