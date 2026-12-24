import pathlib, sys, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from otel_groupby_batch_lint import audit_groupby, audit_pipeline


class T(unittest.TestCase):
    def test_good_keys(self):
        self.assertEqual(audit_groupby({"keys": ["service.name"]}), [])

    def test_no_keys(self):
        self.assertTrue(audit_groupby({"keys": []}))

    def test_high_cardinality(self):
        f = audit_groupby({"keys": ["user.id", "service.name"]})
        self.assertTrue(any("high-cardinality" in x for x in f))

    def test_too_many_keys(self):
        f = audit_groupby({"keys": ["a", "b", "c", "d", "e"]})
        self.assertTrue(any("budget" in x for x in f))

    def test_good_pipeline(self):
        self.assertEqual(
            audit_pipeline(["memory_limiter", "groupbyattrs", "batch"]), []
        )

    def test_batch_before_groupby(self):
        f = audit_pipeline(["batch", "groupbyattrs"])
        self.assertTrue(any("before groupbyattrs" in x for x in f))

    def test_memory_limiter_late(self):
        f = audit_pipeline(["batch", "memory_limiter"])
        self.assertTrue(any("must be" in x for x in f))

    def test_groupby_without_batch_and_duplicate(self):
        self.assertTrue(audit_pipeline(["groupbyattrs"]))
        self.assertTrue(
            any("duplicate" in x for x in audit_pipeline(["batch", "batch"]))
        )


if __name__ == "__main__":
    unittest.main()
