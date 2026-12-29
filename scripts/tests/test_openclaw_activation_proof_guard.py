import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from openclaw_activation_proof_guard import check, REQUIRED


def good():
    r = {
        "restart_at": 100,
        "gateway_death_alerting": True,
        "proofs": {n: {"at": 200} for n in REQUIRED},
    }
    r["proofs"]["heartbeat_runs"] = {"at": 200, "count": 3}
    r["proofs"]["ltm_after_conversation"] = {"at": 200, "count": 1}
    r["proofs"]["version_from_store_path"] = {
        "at": 200,
        "value": "/nix/store/a-openclaw",
    }
    return r


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check(good()), [])

    def test_no_restart(self):
        r = good()
        del r["restart_at"]
        self.assertTrue(any("restart" in f for f in check(r)))

    def test_missing(self):
        r = good()
        del r["proofs"]["slack_connected"]
        self.assertTrue(check(r))

    def test_stale(self):
        r = good()
        r["proofs"]["gateway_health"] = {"at": 50}
        self.assertTrue(any("stale" in f for f in check(r)))

    def test_heartbeats(self):
        r = good()
        r["proofs"]["heartbeat_runs"] = {"at": 200, "count": 2}
        self.assertTrue(check(r))

    def test_ltm_zero(self):
        r = good()
        r["proofs"]["ltm_after_conversation"] = {"at": 200, "count": 0}
        self.assertTrue(check(r))

    def test_version_path(self):
        r = good()
        r["proofs"]["version_from_store_path"] = {"at": 200, "value": "2026.10.7"}
        self.assertTrue(check(r))

    def test_alerting(self):
        r = good()
        r["gateway_death_alerting"] = False
        self.assertTrue(check(r))


if __name__ == "__main__":
    unittest.main()
