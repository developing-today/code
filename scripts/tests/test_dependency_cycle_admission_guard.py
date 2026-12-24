import sys, unittest

sys.path.insert(0, "scripts")
from dependency_cycle_admission_guard import validate, GOOD


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(dict(GOOD)), [])

    def test_mut0(self):
        r = dict(GOOD)
        r["edge_type"] = "owns"
        self.assertTrue(validate(r))

    def test_mut1(self):
        r = dict(GOOD)
        r["to_id"] = "a"
        self.assertTrue(validate(r))

    def test_mut2(self):
        r = dict(GOOD)
        r["creates_cycle"] = True
        self.assertTrue(validate(r))

    def test_mut3(self):
        r = dict(GOOD)
        r["hard_blocker"] = False
        self.assertTrue(validate(r))

    def test_mut4(self):
        r = dict(GOOD)
        r["hierarchy_as_dependency"] = True
        self.assertTrue(validate(r))

    def test_mut5(self):
        r = dict(GOOD)
        r["prose_only"] = True
        self.assertTrue(validate(r))

    def test_mut6(self):
        r = dict(GOOD)
        r["from_id"] = ""
        self.assertTrue(validate(r))


if __name__ == "__main__":
    unittest.main()
