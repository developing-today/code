import sys, unittest

sys.path.insert(0, "scripts")
from six_cliff_curve_record_guard import CliffRun, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([CliffRun("x")]), [])

    def test_bad_0_fanout_run(self):
        self.assertTrue(validate([CliffRun("x", fanout_run=False)]))

    def test_bad_1_replay_run(self):
        self.assertTrue(validate([CliffRun("x", replay_run=False)]))

    def test_bad_2_reproducible(self):
        self.assertTrue(validate([CliffRun("x", reproducible=False)]))

    def test_bad_3_commit_named(self):
        self.assertTrue(validate([CliffRun("x", commit_named=False)]))

    def test_bad_4_curve_recorded(self):
        self.assertTrue(validate([CliffRun("x", curve_recorded=False)]))

    def test_bad_5_cliff_location_recorded(self):
        self.assertTrue(validate([CliffRun("x", cliff_location_recorded=False)]))

    def test_bad_6_book_chapter_recorded(self):
        self.assertTrue(validate([CliffRun("x", book_chapter_recorded=False)]))


if __name__ == "__main__":
    unittest.main()
