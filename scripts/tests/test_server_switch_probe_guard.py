import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from server_switch_probe_guard import check_switches

GOOD = {
    "target": "eu-1",
    "probe": {
        "reachable": True,
        "version_ok": True,
        "auth_ok": True,
        "latency_ms": 120,
    },
    "migrated": True,
    "aborted": False,
}


def mod(**kw):
    r = dict(GOOD)
    r["probe"] = dict(GOOD["probe"])
    r.update(kw)
    return r


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_switches([GOOD]), [])

    def test_missing_probe(self):
        self.assertIn("migrated-without-probe:eu-1", check_switches([mod(probe=None)]))

    def test_unreachable_aborted_clean(self):
        r = mod(migrated=False, aborted=True)
        r["probe"]["reachable"] = False
        self.assertEqual(check_switches([r]), ["target-unreachable:eu-1"])

    def test_version_and_auth(self):
        r = mod(migrated=False, aborted=True)
        r["probe"].update(version_ok=False, auth_ok=False)
        f = check_switches([r])
        self.assertIn("version-incompatible:eu-1", f)
        self.assertIn("auth-not-verified:eu-1", f)

    def test_latency_bound(self):
        r = mod(migrated=False, aborted=True)
        r["probe"]["latency_ms"] = 9000
        self.assertIn("latency-over-bound:eu-1:9000ms", check_switches([r]))

    def test_latency_unmeasured(self):
        r = mod(migrated=False, aborted=True)
        r["probe"]["latency_ms"] = None
        self.assertIn("latency-unmeasured:eu-1", check_switches([r]))

    def test_failed_probe_not_aborted(self):
        r = mod(migrated=False, aborted=False)
        r["probe"]["reachable"] = False
        self.assertIn("failed-probe-not-aborted:eu-1", check_switches([r]))

    def test_aborted_despite_good(self):
        self.assertIn(
            "aborted-despite-good-probe:eu-1",
            check_switches([mod(migrated=False, aborted=True)]),
        )


if __name__ == "__main__":
    unittest.main()
