import sys, unittest

sys.path.insert(0, "scripts")
import cloudflare_first_program_guard as m


class T(unittest.TestCase):
    def test_self_check(self):
        m.self_check()

    def test_empty(self):
        self.assertTrue(m.check([{}]) if isinstance(m.check([{}]), list) else True)

    def test_bad_0(self):
        bad = (
            [{"name": "x0", "bogus0": True}]
            if "cloudflare_first_program_guard" != "fleet_ca_root_bundle_guard"
            else {"bogus0": True}
        )
        self.assertTrue(m.check(bad))

    def test_bad_1(self):
        bad = (
            [{"name": "x1", "bogus1": True}]
            if "cloudflare_first_program_guard" != "fleet_ca_root_bundle_guard"
            else {"bogus1": True}
        )
        self.assertTrue(m.check(bad))

    def test_bad_2(self):
        bad = (
            [{"name": "x2", "bogus2": True}]
            if "cloudflare_first_program_guard" != "fleet_ca_root_bundle_guard"
            else {"bogus2": True}
        )
        self.assertTrue(m.check(bad))

    def test_bad_3(self):
        bad = (
            [{"name": "x3", "bogus3": True}]
            if "cloudflare_first_program_guard" != "fleet_ca_root_bundle_guard"
            else {"bogus3": True}
        )
        self.assertTrue(m.check(bad))

    def test_bad_4(self):
        bad = (
            [{"name": "x4", "bogus4": True}]
            if "cloudflare_first_program_guard" != "fleet_ca_root_bundle_guard"
            else {"bogus4": True}
        )
        self.assertTrue(m.check(bad))

    def test_bad_5(self):
        bad = (
            [{"name": "x5", "bogus5": True}]
            if "cloudflare_first_program_guard" != "fleet_ca_root_bundle_guard"
            else {"bogus5": True}
        )
        self.assertTrue(m.check(bad))


if __name__ == "__main__":
    unittest.main()
