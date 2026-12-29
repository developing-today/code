import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_console_edge_write_guard import validate_edge_write, reconcile

OP = {
    "kind": "queue-enqueue",
    "idempotency_key": "k1",
    "actor": "pm-console-edge",
    "laptop_stale_confirmed": True,
    "journal_entry": True,
    "target": "task-1",
    "base_state": "open",
    "payload_hash": "h1",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate_edge_write(OP), [])

    def test_no_idempotency_key_refused(self):
        self.assertTrue(validate_edge_write(dict(OP, idempotency_key=None)))

    def test_impersonation_refused(self):
        self.assertTrue(validate_edge_write(dict(OP, actor="laptop")))

    def test_laptop_not_stale_refused(self):
        self.assertTrue(validate_edge_write(dict(OP, laptop_stale_confirmed=False)))

    def test_destructive_refused(self):
        self.assertTrue(validate_edge_write(dict(OP, destructive=True)))

    def test_unallowlisted_kind_refused(self):
        self.assertTrue(validate_edge_write(dict(OP, kind="github-force-push")))

    def test_duplicate_key_collapses(self):
        kept, f = reconcile([OP, dict(OP)], {"task-1": "open"})
        self.assertEqual(kept, [OP])
        self.assertEqual(f, [])

    def test_conflict_named_not_overwritten(self):
        kept, f = reconcile([OP], {"task-1": "done"})
        self.assertEqual(kept, [])
        self.assertTrue(f)
        kept, f = reconcile([OP, dict(OP, payload_hash="h2")], {"task-1": "open"})
        self.assertTrue(f)


if __name__ == "__main__":
    unittest.main()
