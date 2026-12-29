import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from provision_by_name_guard import audit_dispatch, tier_verdict, TIERS

GOOD = {s["secret"]: "${{ secrets." + s["secret"] + " }}" for s in TIERS.values()}


class T(unittest.TestCase):
    def test_good_clean(self):
        self.assertEqual(audit_dispatch("fleet http health", GOOD), [])

    def test_secret_in_command_flagged(self):
        self.assertTrue(audit_dispatch("x ${{ secrets.A }}", GOOD))

    def test_missing_t2_flagged(self):
        env = dict(GOOD)
        del env["LAPTOP_AGENT_TOKEN"]
        self.assertTrue(any("T2" in f for f in audit_dispatch("x", env)))

    def test_wrong_secret_flagged(self):
        env = dict(GOOD)
        env["FLEET_PROXY_ENV"] = "${{ secrets.OTHER }}"
        self.assertTrue(any("wrong secret" in f for f in audit_dispatch("x", env)))

    def test_unprovisioned_is_finding_not_zero(self):
        self.assertEqual(
            tier_verdict("T2", False, 0, 5)["verdict"], "provisioning-finding"
        )

    def test_pass(self):
        self.assertEqual(tier_verdict("T3", True, 5, 5)["verdict"], "pass")

    def test_partial_fails(self):
        self.assertEqual(tier_verdict("T3", True, 4, 5)["verdict"], "fail")

    def test_unknown_tier_refused(self):
        self.assertEqual(tier_verdict("T9", True, 1, 1)["verdict"], "refuse")


if __name__ == "__main__":
    unittest.main()
