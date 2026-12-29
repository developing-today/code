import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from keyring_restart_recovery_guard import evaluate


def codes(events):
    return {f["code"] for f in evaluate(events)}


GOOD = [
    {"kind": "daemon-restart", "at": 0, "in_session": False},
    {"kind": "unlock", "at": 5, "mode": "auto", "source": "pam-session"},
    {"kind": "probe", "at": 10, "consumer": "agy", "result": "ok"},
]


class T(unittest.TestCase):
    def test_clean_recovery(self):
        self.assertEqual(evaluate(GOOD), [])

    def test_in_session_restart_needs_no_reunlock(self):
        events = [
            {"kind": "daemon-restart", "at": 0, "in_session": True},
            {"kind": "probe", "at": 10, "consumer": "agy", "result": "ok"},
        ]
        self.assertEqual(evaluate(events), [])

    def test_silent_locked_restart(self):
        events = [
            {"kind": "daemon-restart", "at": 0, "in_session": False},
            {"kind": "probe", "at": 10, "consumer": "agy", "result": "locked"},
        ]
        self.assertEqual(
            codes(events),
            {
                "probe-before-unlock",
                "restart-without-reunlock",
                "locked-probe-unalerted",
            },
        )

    def test_locked_probe_alerted(self):
        events = GOOD[:2] + [
            {"kind": "probe", "at": 10, "consumer": "agy", "result": "locked"},
            {"kind": "alert", "at": 20},
        ]
        self.assertEqual(evaluate(events), [])

    def test_manual_only_recovery(self):
        events = [
            {"kind": "daemon-restart", "at": 0, "in_session": False},
            {"kind": "unlock", "at": 5, "mode": "manual"},
            {"kind": "probe", "at": 10, "consumer": "agy", "result": "ok"},
        ]
        self.assertEqual(codes(events), {"manual-unlock-only-recovery"})

    def test_plaintext_unlock_source(self):
        events = [
            GOOD[0],
            {"kind": "unlock", "at": 5, "mode": "auto", "source": "plaintext-file"},
            GOOD[2],
        ]
        self.assertEqual(codes(events), {"plaintext-unlock-source"})

    def test_restart_unprobed(self):
        events = GOOD[:2]
        self.assertEqual(codes(events), {"restart-unprobed"})

    def test_second_restart_closes_first(self):
        events = GOOD + [{"kind": "daemon-restart", "at": 100, "in_session": False}]
        self.assertEqual(
            codes(events), {"restart-unprobed", "restart-without-reunlock"}
        )

    def test_no_events_clean(self):
        self.assertEqual(evaluate([]), [])


if __name__ == "__main__":
    unittest.main()
