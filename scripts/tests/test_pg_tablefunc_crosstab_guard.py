import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_tablefunc_crosstab_guard import audit_sql


class TablefuncCrosstabGuardTest(unittest.TestCase):
    def test_two_arg_crosstab_ok(self):
        sql = ("SELECT * FROM crosstab('SELECT row, cat, val FROM t', "
               "'SELECT DISTINCT cat FROM t') AS t(row int, a int);")
        self.assertEqual(audit_sql(sql), [])

    def test_one_arg_crosstab_flagged(self):
        sql = "SELECT * FROM crosstab('SELECT row, cat, val FROM t') t(a int);"
        self.assertEqual(len(audit_sql(sql)), 1)

    def test_crosstab_commas_inside_quotes_not_split(self):
        sql = ("SELECT * FROM crosstab('SELECT a, b FROM t', "
               "'SELECT c, d FROM u') AS t(a int);")
        self.assertEqual(audit_sql(sql), [])

    def test_connectby_with_depth_ok(self):
        sql = ("SELECT * FROM connectby('t','id','pid','ord',10) "
               "AS t(id int, pid int, lvl int);")
        self.assertEqual(audit_sql(sql), [])

    def test_connectby_without_depth_flagged(self):
        sql = "SELECT * FROM connectby('t','id','pid') AS t(id int);"
        self.assertEqual(len(audit_sql(sql)), 1)

    def test_connectby_zero_depth_flagged(self):
        sql = ("SELECT * FROM connectby('t','id','pid','ord',0) "
               "AS t(id int);")
        self.assertEqual(len(audit_sql(sql)), 1)

    def test_normal_rand_negative_count_flagged(self):
        self.assertEqual(
            len(audit_sql("SELECT * FROM normal_rand(10, 2, -5);")), 1)

    def test_normal_rand_ok(self):
        self.assertEqual(audit_sql("SELECT * FROM normal_rand(10, 2, 100);"),
                         [])


if __name__ == "__main__":
    unittest.main()
