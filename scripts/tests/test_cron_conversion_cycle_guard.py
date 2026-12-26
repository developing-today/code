import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cron_conversion_cycle_guard import Conversion, cycle_check, plan

ITEMS = frozenset({"a", "b"})


def conv(**kw):
    base = dict(
        job="pm-git-sync",
        disposition="convert",
        old_period_hours=24,
        replacement_ran_hours=25,
        items_old_would_notice=ITEMS,
        items_in_event_log=ITEMS,
        items_drained=ITEMS,
    )
    base.update(kw)
    return Conversion(**base)


class T(unittest.TestCase):
    def test_full_cycle_passes(self):
        self.assertEqual(cycle_check(conv()), [])

    def test_short_cycle_refused(self):
        self.assertTrue(cycle_check(conv(replacement_ran_hours=23)))

    def test_missed_item_named(self):
        findings = cycle_check(conv(items_in_event_log=frozenset({"a"})))
        self.assertTrue(any("missing" in f for f in findings))

    def test_undrained_item_named(self):
        findings = cycle_check(conv(items_drained=frozenset({"a"})))
        self.assertTrue(any("not drained" in f for f in findings))

    def test_keep_rows_untouched(self):
        for disposition in ("keep", "keep_as_backstop", "to_c3"):
            self.assertEqual(
                cycle_check(conv(disposition=disposition, replacement_ran_hours=0)), []
            )

    def test_inert_retire_needs_empty_proof(self):
        inert = conv(
            disposition="retire",
            replacement_ran_hours=0,
            inert_config_proven_empty=True,
        )
        self.assertEqual(cycle_check(inert), [])
        unproven = conv(disposition="retire", replacement_ran_hours=0)
        self.assertTrue(cycle_check(unproven))

    def test_one_at_a_time(self):
        other = conv(job="fleet-feed-collector")
        self.assertTrue(plan([conv(), other], None))
        self.assertTrue(plan([other], in_flight="pm-git-sync"))
        self.assertEqual(plan([conv()], in_flight="pm-git-sync"), [])

    def test_every_job_dispositioned(self):
        self.assertTrue(plan([conv(disposition="unknown")], None))
        self.assertTrue(cycle_check(conv(disposition="unknown")))


if __name__ == "__main__":
    unittest.main()
