import sys, unittest

sys.path.insert(0, "scripts")
from pm_migration_fallback_drill_guard import check_migration, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_migration(_good()), [])

    def test_bad_0(self):
        r = _good()
        r["fallback_order"] = ["tailscale-dns", "cloudflare-tunnel"]
        self.assertTrue(check_migration(r), "wrong order")

    def test_bad_1(self):
        r = _good()
        r["drill_age_days"] = 99
        self.assertTrue(check_migration(r), "stale drill")

    def test_bad_2(self):
        r = _good()
        r["parity_checked"] = False
        self.assertTrue(check_migration(r), "no parity")

    def test_bad_3(self):
        r = _good()
        r["rollback_named"] = False
        self.assertTrue(check_migration(r), "rollback unnamed")

    def test_bad_4(self):
        r = _good()
        r["laptop_off_demonstrated"] = False
        self.assertTrue(check_migration(r), "laptop off asserted")

    def test_bad_5(self):
        r = _good()
        r["drill_passed"] = False
        self.assertTrue(check_migration(r), "cutover no drill pass")

    def test_bad_6(self):
        r = _good()
        r.pop("drill_age_days")
        self.assertTrue(check_migration(r), "drill unrecorded")


if __name__ == "__main__":
    unittest.main()
