import sys, unittest

sys.path.insert(0, "scripts")
from lifecycle_hooks_gate_guard import validate, GOOD


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(dict(GOOD)), [])

    def test_mut0(self):
        r = dict(GOOD)
        r["hook_order"] = ["commit"]
        self.assertTrue(validate(r))

    def test_mut1(self):
        r = dict(GOOD)
        r["signed"] = False
        self.assertTrue(validate(r))

    def test_mut2(self):
        r = dict(GOOD)
        r["validated"] = False
        self.assertTrue(validate(r))

    def test_mut3(self):
        r = dict(GOOD)
        r["replayed"] = True
        self.assertTrue(validate(r))

    def test_mut4(self):
        r = dict(GOOD)
        r["tenant_authorized"] = False
        self.assertTrue(validate(r))

    def test_mut5(self):
        r = dict(GOOD)
        r["reentrant"] = True
        self.assertTrue(validate(r))

    def test_mut6(self):
        r = dict(GOOD)
        r["bounded_context"] = False
        self.assertTrue(validate(r))


if __name__ == "__main__":
    unittest.main()
