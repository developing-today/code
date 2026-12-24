import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from quota_scrape_guard import (ScrapeGuardError, classify, staleness,
                                wedge_verdict)

OK = {"endpoint_ok": True, "page_responsive": True, "fetch_ok": True}

class T(unittest.TestCase):
    def test_classification_distinguishes_all_classes(self):
        self.assertEqual(classify(OK), "ok")
        self.assertEqual(classify({}), "cdp-down")
        self.assertEqual(classify({"endpoint_ok": True}),
                         "browser-wedged")
        self.assertEqual(classify({**OK, "login_page": True}),
                         "session-expired")
        self.assertEqual(classify({**OK, "fetch_ok": False}),
                         "data-fetch-failing")
    def test_wrong_profile_is_session_expired_not_cdp_down(self):
        probe = {"endpoint_ok": True, "page_responsive": True,
                 "login_page": True, "fetch_ok": False}
        self.assertEqual(wedge_verdict(probe)["action"], "attention")
    def test_wedge_restart_must_prove_fresh_read(self):
        probe = {"endpoint_ok": True, "page_responsive": False}
        self.assertEqual(wedge_verdict(probe)["action"],
                         "restart-and-verify")
        self.assertEqual(wedge_verdict(probe, True)["action"],
                         "recovered")
        self.assertEqual(wedge_verdict(probe, False)["action"],
                         "escalate")
    def test_stale_creates_one_deduped_repair(self):
        out = staleness("mistral", "browser-wedged", 7200, 3600)
        self.assertEqual(out["action"], "create-repair")
        self.assertEqual(out["dedupe_key"],
                         "quota-scrape-repair:mistral:browser-wedged")
    def test_still_stale_reescalates_not_silence(self):
        out = staleness("mistral", "cdp-down", 8000, 3600,
                        prior_escalation=True)
        self.assertEqual(out["action"], "re-escalate")
        hold = staleness("mistral", "cdp-down", 4000, 3600,
                         prior_escalation=True)
        self.assertEqual(hold["action"], "hold")
    def test_fresh_read_auto_closes(self):
        out = staleness("mistral", "ok", 10, 3600,
                        prior_escalation=True)
        self.assertEqual(out["action"], "auto-close")
        self.assertEqual(staleness("mistral", "cdp-down", 10, 3600)
                         ["action"], "none")
    def test_invalid_inputs_fail_closed(self):
        with self.assertRaises(ScrapeGuardError):
            staleness("mistral", "mystery", 7200, 3600)
        with self.assertRaises(ScrapeGuardError):
            staleness("mistral", "cdp-down", float("nan"), 3600)
        with self.assertRaises(ScrapeGuardError):
            staleness("", "cdp-down", 7200, 3600)

if __name__ == "__main__":
    unittest.main()
