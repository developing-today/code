import sys, unittest

sys.path.insert(0, "scripts")
from deployable_source_rollback_guard import validate, GOOD


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(dict(GOOD)), [])

    def test_mut0(self):
        r = dict(GOOD)
        r["entrypoints"] = []
        self.assertTrue(validate(r))

    def test_mut1(self):
        r = dict(GOOD)
        r["dashboard"] = False
        self.assertTrue(validate(r))

    def test_mut2(self):
        r = dict(GOOD)
        r["kill_switch"] = False
        self.assertTrue(validate(r))

    def test_mut3(self):
        r = dict(GOOD)
        r["retention_policy"] = ""
        self.assertTrue(validate(r))

    def test_mut4(self):
        r = dict(GOOD)
        r["retry_policy"] = ""
        self.assertTrue(validate(r))

    def test_mut5(self):
        r = dict(GOOD)
        r["rollback_plan"] = ""
        self.assertTrue(validate(r))

    def test_mut6(self):
        r = dict(GOOD)
        r["states_reported"] = ["done"]
        self.assertTrue(validate(r))


if __name__ == "__main__":
    unittest.main()
