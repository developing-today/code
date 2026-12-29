import sys, unittest

sys.path.insert(0, "scripts")
from r2_hash_amplification_guard import validate, GOOD


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(dict(GOOD)), [])

    def test_mut0(self):
        r = dict(GOOD)
        r["hash_backend"] = "pure-ts"
        self.assertTrue(validate(r))

    def test_mut1(self):
        r = dict(GOOD)
        r["ms_per_8mib"] = 461
        self.assertTrue(validate(r))

    def test_mut2(self):
        r = dict(GOOD)
        r["write_passes"] = 3
        r["server_side_copy"] = False
        self.assertTrue(validate(r))

    def test_mut3(self):
        r = dict(GOOD)
        r["read_passes"] = 2
        self.assertTrue(validate(r))

    def test_mut4(self):
        r = dict(GOOD)
        r["range_read_claims_full_hash"] = True
        self.assertTrue(validate(r))

    def test_mut5(self):
        r = dict(GOOD)
        r["receipt_bound"] = False
        self.assertTrue(validate(r))

    def test_mut6(self):
        r = dict(GOOD)
        r["temp_leak_unbounded"] = True
        self.assertTrue(validate(r))


if __name__ == "__main__":
    unittest.main()
