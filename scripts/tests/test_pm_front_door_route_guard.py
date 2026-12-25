import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from pm_front_door_route_guard import check_front_door, check_surface


def good(name, state="hosted"):
    return {
        "name": name,
        "route_state": state,
        "write_auto_fallback": False,
        "read_fallback": True,
        "fallback_visible": True,
        "health": {"tier": state, "deployed_commit": "abc1234", "age_seconds": 120},
    }


def door(surfaces, **kw):
    base = {
        "tunnel_declared": True,
        "access_posture_declared": True,
        "direct_origin_exposed": False,
    }
    base.update(kw)
    return check_front_door(surfaces, **base)


class PmFrontDoorRouteGuardTest(unittest.TestCase):
    def test_good_door_passes(self):
        self.assertEqual(door([good("alerts"), good("queue", "tunnel")]), [])

    def test_bad_route_state(self):
        s = good("alerts", "sideways")
        self.assertIn("alerts:bad-route-state", check_surface(s))

    def test_writes_never_auto_fall(self):
        s = good("alerts")
        s["write_auto_fallback"] = True
        self.assertIn("alerts:write-auto-fallback", check_surface(s))

    def test_read_fallback_must_be_visible(self):
        s = good("alerts")
        s["fallback_visible"] = False
        self.assertIn("alerts:invisible-read-fallback", check_surface(s))

    def test_health_fields_required(self):
        s = good("alerts")
        s["health"] = {"tier": "hosted"}
        findings = check_surface(s)
        self.assertIn("alerts:health-missing-deployed_commit", findings)
        self.assertIn("alerts:health-missing-age_seconds", findings)

    def test_health_tier_mismatch_is_unshown_flip(self):
        s = good("alerts", "tunnel")
        s["health"]["tier"] = "hosted"
        self.assertIn("alerts:health-tier-mismatch", check_surface(s))

    def test_tunnel_must_be_declared(self):
        self.assertIn(
            "tunnel-not-declared-in-repo",
            door([good("queue", "tunnel")], tunnel_declared=False),
        )

    def test_origin_exposure_and_access(self):
        findings = door(
            [good("alerts")], access_posture_declared=False, direct_origin_exposed=True
        )
        self.assertIn("access-posture-not-declared", findings)
        self.assertIn("direct-origin-exposed", findings)


if __name__ == "__main__":
    unittest.main()
