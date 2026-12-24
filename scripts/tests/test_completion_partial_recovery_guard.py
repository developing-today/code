import sys, unittest

sys.path.insert(0, "scripts")
from completion_partial_recovery_guard import validate, GOOD


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(dict(GOOD)), [])

    def test_mut0(self):
        r = dict(GOOD)
        r["state"] = "done"
        self.assertTrue(validate(r))

    def test_mut1(self):
        r = dict(GOOD)
        r["reported_complete"] = True
        self.assertTrue(validate(r))

    def test_mut2(self):
        r = dict(GOOD)
        r["operation_id"] = ""
        self.assertTrue(validate(r))

    def test_mut3(self):
        r = dict(GOOD)
        r["ambiguous_outcome"] = True
        r["assumed_success"] = True
        self.assertTrue(validate(r))

    def test_mut4(self):
        r = dict(GOOD)
        r["recovery_repeats_effect"] = True
        self.assertTrue(validate(r))

    def test_mut5(self):
        r = dict(GOOD)
        r["state"] = "recovering"
        r["idempotency_key"] = ""
        self.assertTrue(validate(r))

    def test_mut6(self):
        r = dict(GOOD)
        r["state"] = "rolled_back"
        self.assertTrue(validate(r))


if __name__ == "__main__":
    unittest.main()
