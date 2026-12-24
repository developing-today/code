import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from override_removal_readiness_guard import RECORDED_BROKEN_REV, readiness


class T(unittest.TestCase):
    def test_unchanged_pin_keeps_override(self):
        r = readiness(RECORDED_BROKEN_REV, None)
        self.assertEqual(r["action"], "keep_override")
        self.assertEqual(r["reason"], "pin_unchanged_since_recorded_breakage")

    def test_unchanged_pin_even_with_claimed_build_keeps(self):
        r = readiness(RECORDED_BROKEN_REV, {"rev": RECORDED_BROKEN_REV, "ok": True})
        self.assertEqual(r["action"], "keep_override")

    def test_advanced_pin_without_evidence_keeps(self):
        self.assertEqual(readiness("newrev", None)["reason"], "no_stock_build_evidence")

    def test_evidence_from_other_rev_never_authorizes(self):
        r = readiness("newrev", {"rev": "otherrev", "ok": True})
        self.assertEqual(r["action"], "keep_override")
        self.assertEqual(r["reason"], "evidence_rev_mismatch")

    def test_stock_still_broken_keeps_with_detail(self):
        r = readiness(
            "newrev", {"rev": "newrev", "ok": False, "detail": "Cabal-7620 pkg-config"}
        )
        self.assertEqual(r["action"], "keep_override")
        self.assertIn("pkg-config", r["detail"])

    def test_advanced_pin_and_stock_builds_removes(self):
        r = readiness("newrev", {"rev": "newrev", "ok": True})
        self.assertEqual(r["action"], "remove_override")
        self.assertEqual(r["pin_rev"], "newrev")

    def test_removal_names_closure_verification(self):
        r = readiness("newrev", {"rev": "newrev", "ok": True})
        self.assertIn("misfortune", r["verify"])

    def test_recorded_rev_is_the_measured_one(self):
        self.assertEqual(
            RECORDED_BROKEN_REV, "d5cc6833999746cffdfe0598f7bc801a57b887a9"
        )


if __name__ == "__main__":
    unittest.main()
