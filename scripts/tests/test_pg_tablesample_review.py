import sys, unittest

sys.path.insert(0, "scripts")
from pg_tablesample_review import parse, expected_rows, review


class T(unittest.TestCase):
    def test_parse_bernoulli(self):
        self.assertEqual(
            parse("SELECT * FROM t TABLESAMPLE BERNOULLI (10) REPEATABLE (42)"),
            [{"method": "BERNOULLI", "percent": 10.0, "seed": 42.0}],
        )

    def test_parse_system_no_seed(self):
        self.assertEqual(
            parse("select * from t tablesample system (2.5)")[0]["seed"], None
        )

    def test_expected_rows_pre_where(self):
        self.assertEqual(expected_rows(1_000_000, 10, 0.5), 50_000)

    def test_expected_rows_bad_percent(self):
        with self.assertRaises(ValueError):
            expected_rows(100, 0)

    def test_qa_needs_repeatable(self):
        f = review("SELECT * FROM t TABLESAMPLE BERNOULLI (10)", purpose="qa")
        self.assertEqual(f[0][0], "error")

    def test_system_clustered_warning(self):
        f = review(
            "SELECT * FROM t TABLESAMPLE SYSTEM (10) REPEATABLE (1)", clustered=True
        )
        self.assertTrue(any("SYSTEM" in m for _, m in f))

    def test_hundred_percent(self):
        f = review("SELECT * FROM t TABLESAMPLE BERNOULLI (100)")
        self.assertTrue(any("100%" in m for _, m in f))

    def test_no_tablesample(self):
        self.assertEqual(review("SELECT * FROM t WHERE x=1"), [])


if __name__ == "__main__":
    unittest.main()
