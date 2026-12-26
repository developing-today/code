import sys, unittest

sys.path.insert(0, "scripts")
from audit_ledger_continuation_guard import validate, GOOD


class T(unittest.TestCase):
    def test_sequence_monotonic(self):
        r = dict(GOOD)
        r["sequence"] = 0
        self.assertIn("sequence_monotonic", validate(r))

    def test_backlink_present(self):
        r = dict(GOOD)
        r["previous_url"] = "x"
        self.assertIn("backlink_present", validate(r))

    def test_rows_accounted(self):
        r = dict(GOOD)
        r["rows_dropped"] = 1
        self.assertIn("rows_accounted", validate(r))

    def test_ceiling_respected(self):
        r = dict(GOOD)
        r["comment_chars"] = 99999
        self.assertIn("ceiling_respected", validate(r))

    def test_hash_chained(self):
        r = dict(GOOD)
        r["prev_hash"] = "x"
        self.assertIn("hash_chained", validate(r))

    def test_continuation_named(self):
        r = dict(GOOD)
        r["continuation_of"] = 0
        self.assertIn("continuation_named", validate(r))

    def test_verdicts_present(self):
        r = dict(GOOD)
        r["verdict_count"] = 0
        self.assertIn("verdicts_present", validate(r))

    def test_no_duplicate_rows(self):
        r = dict(GOOD)
        r["duplicate_rows"] = 1
        self.assertIn("no_duplicate_rows", validate(r))


if __name__ == "__main__":
    unittest.main()
