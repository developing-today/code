import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bounded_reconcile_cli_guard import GOOD, validate


class T(unittest.TestCase):
    def bad(self, mut):
        r = copy.deepcopy(GOOD)
        mut(r)
        self.assertTrue(validate(r), r)

    def test_good(self):
        self.assertEqual(validate(GOOD), [])

    def test_no_capability(self):
        self.bad(lambda r: r.update(capability=None))

    def test_unbounded_page(self):
        self.bad(lambda r: r.update(page_size=0))

    def test_page_over(self):
        self.bad(lambda r: r.update(page_size=99999))

    def test_busy_watch(self):
        self.bad(lambda r: r.update(watch_interval_seconds=0))

    def test_mutate_no_apply(self):
        self.bad(lambda r: r.update(apply_explicit=False))

    def test_readonly_mutates(self):
        self.bad(lambda r: r.update(capability="read-only"))

    def test_partial_complete(self):
        self.bad(lambda r: r.update(partial=True))

    def test_resume_no_cursor(self):
        self.bad(lambda r: r.update(cursor=None))


if __name__ == "__main__":
    unittest.main()
