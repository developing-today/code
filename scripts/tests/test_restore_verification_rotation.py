import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from restore_verification_rotation import (
    STORES,
    WEEK_SECONDS,
    Ledger,
    due_slot,
    rotation,
    watchdog_findings,
)

LEGS = ["fleet-queue", "general", "id"]
NOW = 100 * WEEK_SECONDS


def full_ledger(at=NOW - WEEK_SECONDS, ok=True):
    led = Ledger()
    for leg in LEGS:
        for store in STORES:
            led.record(leg, store, at=at, ok=ok)
    return led


class T(unittest.TestCase):
    def test_cycle_covers_leg_x_store(self):
        slots = rotation(LEGS)
        self.assertEqual(
            {(s.leg, s.store) for s in slots}, {(l, st) for l in LEGS for st in STORES}
        )

    def test_due_slot_wraps(self):
        self.assertEqual(due_slot(LEGS, 0), due_slot(LEGS, len(rotation(LEGS))))

    def test_empty_mesh_refused(self):
        with self.assertRaises(ValueError):
            due_slot([], 0)

    def test_fresh_all_pass(self):
        self.assertEqual(watchdog_findings(full_ledger(), LEGS, now=NOW), [])

    def test_never_verified_named(self):
        findings = watchdog_findings(Ledger(), LEGS, now=NOW)
        self.assertEqual(len(findings), 9)
        self.assertTrue(all("never" in f for f in findings))

    def test_failed_named(self):
        led = full_ledger()
        led.record("id", "r2", at=NOW, ok=False)
        self.assertTrue(
            any(
                "id/r2" in f and "FAILED" in f
                for f in watchdog_findings(led, LEGS, now=NOW)
            )
        )

    def test_overdue_quarter_named(self):
        led = full_ledger(at=NOW - 14 * WEEK_SECONDS)
        findings = watchdog_findings(led, LEGS, now=NOW)
        self.assertEqual(len(findings), 9)
        self.assertTrue(all("overdue" in f for f in findings))

    def test_unknown_store_refused(self):
        with self.assertRaises(ValueError):
            Ledger().record("id", "tape", at=NOW, ok=True)


if __name__ == "__main__":
    unittest.main()
