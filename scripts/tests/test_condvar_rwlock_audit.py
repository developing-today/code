"""Condvar/RwLock audit tests (#24736)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "condvar_rwlock_audit.py"
spec = importlib.util.spec_from_file_location("condvar_rwlock_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

P = Path("pkgs/x/src/lib.rs")


class CondvarRwlockAuditTest(unittest.TestCase):
    def test_bare_wait_flagged(self):
        result = mod.audit_source(
            P,
            """
            fn block(pair: &Pair) {
                let mut guard = pair.0.lock().unwrap();
                guard = pair.1.wait(guard).unwrap();
            }
        """,
        )
        kinds = [f["kind"] for f in result["findings"]]
        self.assertEqual(kinds, ["bare-wait"])

    def test_predicate_loop_wait_not_flagged(self):
        result = mod.audit_source(
            P,
            """
            fn block(pair: &Pair) {
                let mut guard = pair.0.lock().unwrap();
                while !guard.ready {
                    guard = pair.1.wait(guard).unwrap();
                }
            }
        """,
        )
        self.assertEqual(result["findings"], [])

    def test_wait_while_counted_not_flagged(self):
        result = mod.audit_source(
            P,
            """
            fn block(pair: &Pair) {
                let guard = pair.0.lock().unwrap();
                let _g = pair.1.wait_while(guard, |s| !s.ready).unwrap();
            }
        """,
        )
        self.assertEqual(result["findings"], [])
        self.assertEqual(result["wait_while"], 1)

    def test_nested_read_flagged(self):
        result = mod.audit_source(
            P,
            """
            fn read_both(lock: &RwLock<State>) -> u32 {
                let first = lock.read().unwrap();
                let second = lock.read().unwrap();
                first.x + second.y
            }
        """,
        )
        kinds = [f["kind"] for f in result["findings"]]
        self.assertEqual(kinds, ["nested-read"])

    def test_dropped_guard_not_flagged(self):
        result = mod.audit_source(
            P,
            """
            fn read_twice(lock: &RwLock<State>) -> u32 {
                let first = lock.read().unwrap();
                let x = first.x;
                drop(first);
                let second = lock.read().unwrap();
                x + second.y
            }
        """,
        )
        self.assertEqual(result["findings"], [])

    def test_reads_in_separate_fns_not_flagged(self):
        result = mod.audit_source(
            P,
            """
            fn a(lock: &RwLock<State>) -> u32 {
                lock.read().unwrap().x
            }
            fn b(lock: &RwLock<State>) -> u32 {
                lock.read().unwrap().y
            }
        """,
        )
        self.assertEqual(result["findings"], [])

    def test_commented_wait_ignored(self):
        result = mod.audit_source(
            P,
            """
            fn a() {
                // guard = pair.1.wait(guard).unwrap();
            }
        """,
        )
        self.assertEqual(result["findings"], [])


if __name__ == "__main__":
    unittest.main()
