import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import rust_atomic_ordering_audit as audit  # noqa: E402


def codes(findings):
    return {f.code for f in findings}


class AtomicOrderingAuditTest(unittest.TestCase):
    def test_paired_release_store_passes(self):
        src = (
            "// paired with the Acquire load in poll()\n"
            "flag.store(true, Ordering::Release);\n"
        )
        self.assertEqual(audit.validate_source(src), [])

    def test_unpaired_acquire_load_warns(self):
        src = "let ready = flag.load(Ordering::Acquire);\n"
        findings = audit.validate_source(src)
        self.assertIn("unpaired-ordering", codes(findings))
        self.assertEqual(audit.errors(findings), [])

    def test_relaxed_needs_no_pair(self):
        src = "counter.fetch_add(1, Ordering::Relaxed);\n"
        self.assertEqual(audit.validate_source(src), [])

    def test_store_acquire_is_illegal(self):
        src = "flag.store(true, Ordering::Acquire);\n"
        self.assertIn("store-ordering", codes(audit.validate_source(src)))

    def test_load_release_is_illegal(self):
        src = "let v = flag.load(Ordering::Release);\n"
        self.assertIn("load-ordering", codes(audit.validate_source(src)))

    def test_compare_exchange_failure_release_is_illegal(self):
        src = (
            "// paired edge: synchronizes with claim()\n"
            "x.compare_exchange(0, 1, Ordering::AcqRel, "
            "Ordering::Release);\n"
        )
        self.assertIn("failure-ordering", codes(audit.validate_source(src)))

    def test_compare_exchange_failure_stronger_than_success(self):
        src = (
            "// paired edge: synchronizes with claim()\n"
            "x.compare_exchange_weak(0, 1, Ordering::Relaxed, "
            "Ordering::SeqCst);\n"
        )
        self.assertIn(
            "failure-stronger-than-success", codes(audit.validate_source(src))
        )

    def test_acqrel_rmw_with_pair_comment_passes(self):
        src = (
            "// sync edge paired with the Release store in arm()\n"
            "let old = state.swap(2, Ordering::AcqRel);\n"
        )
        self.assertEqual(audit.validate_source(src), [])


if __name__ == "__main__":
    unittest.main()
