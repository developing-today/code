import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from ledger_surface_freshness_guard import SURFACES, check_surface, check_wave


def good(name):
    return {
        "name": name,
        "data_plane": "fleet-platform-turso",
        "freshness_age_seconds": 60,
        "stale_banner": False,
        "invents_data_on_gap": False,
        "moved": "read path",
        "stayed": "ledger writes",
        "deploy_rollback": "version flip",
    }


class LedgerSurfaceFreshnessGuardTest(unittest.TestCase):
    def test_good_wave_passes(self):
        self.assertEqual(
            check_wave(
                [good(n) for n in SURFACES],
                write_amp_checked=True,
                push_s4_landed=False,
                preferences_redirect_live=False,
            ),
            [],
        )

    def test_unknown_surface_refused(self):
        self.assertEqual(check_surface(good("nope")), ["unknown-surface:nope"])

    def test_missing_surface_named(self):
        findings = check_wave(
            [good("alerts")],
            write_amp_checked=True,
            push_s4_landed=True,
            preferences_redirect_live=False,
        )
        self.assertIn("missing-surface:dns", findings)

    def test_unknown_freshness_fails(self):
        s = good("alerts")
        s["freshness_age_seconds"] = None
        self.assertIn("alerts:freshness-unknown", check_surface(s))

    def test_stale_needs_banner(self):
        s = good("dns")
        s["freshness_age_seconds"] = 99999
        self.assertIn("dns:stale-without-banner", check_surface(s))
        s["stale_banner"] = True
        self.assertEqual(check_surface(s), [])

    def test_invented_data_refused(self):
        s = good("comments")
        s["invents_data_on_gap"] = True
        self.assertIn("comments:invents-data-on-gap", check_surface(s))

    def test_write_amp_check_required(self):
        findings = check_wave(
            [good(n) for n in SURFACES],
            write_amp_checked=False,
            push_s4_landed=True,
            preferences_redirect_live=False,
        )
        self.assertIn("write-amplification-check-not-recorded", findings)

    def test_redirect_waits_for_s4(self):
        findings = check_wave(
            [good(n) for n in SURFACES],
            write_amp_checked=True,
            push_s4_landed=False,
            preferences_redirect_live=True,
        )
        self.assertIn("preferences-redirect-before-14084-s4", findings)


if __name__ == "__main__":
    unittest.main()
