"""Lane CD helper tests (#902 #1248 #1340 #1191)."""

import importlib.util
import sys
import unittest
from datetime import date, datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod  # dataclass resolution needs registration
    spec.loader.exec_module(mod)
    return mod


dns = load("dns_register_check")
mel = load("model_event_log")
meta = load("meta_reviewer_score")
pilot = load("routing_pilot_score")

TODAY = date(2026, 12, 24)


def domain(**kw):
    base = dict(
        domain="example.com",
        registrar="porkbun",
        renewal_date=date(2027, 6, 1),
        auto_renew=True,
        renewal_price_usd=12.0,
        usage="in-use",
        plan="",
    )
    base.update(kw)
    return dns.DomainRecord(**base)


class DnsRegisterTest(unittest.TestCase):
    def test_urgency_bands(self):
        self.assertEqual(
            dns.renewal_urgency(domain(renewal_date=date(2026, 12, 1)), TODAY),
            "expired",
        )
        self.assertEqual(
            dns.renewal_urgency(domain(renewal_date=date(2027, 1, 10)), TODAY),
            "critical",
        )
        self.assertEqual(
            dns.renewal_urgency(domain(renewal_date=date(2027, 3, 1)), TODAY), "soon"
        )
        self.assertEqual(dns.renewal_urgency(domain(), TODAY), "ok")

    def test_auto_renew_off_critical_flagged(self):
        rec = domain(renewal_date=date(2027, 1, 5), auto_renew=False)
        self.assertTrue(
            any("auto-renew off" in f for f in dns.record_findings(rec, TODAY))
        )

    def test_unused_without_plan_flagged_earmarked_with_plan_clean(self):
        self.assertTrue(dns.record_findings(domain(usage="unused"), TODAY))
        self.assertEqual(
            dns.record_findings(domain(usage="earmarked", plan="cluster"), TODAY), []
        )

    def test_unknown_price_and_duplicate(self):
        recs = [domain(renewal_price_usd=None), domain()]
        findings = dns.register_findings(recs, TODAY)
        flat = " ".join(findings["example.com"])
        self.assertIn("price unknown", flat)
        self.assertIn("duplicate", flat)

    def test_next_renewals_and_cost(self):
        recs = [
            domain(domain="b.com", renewal_date=date(2027, 2, 1)),
            domain(
                domain="a.com", renewal_date=date(2026, 12, 1), renewal_price_usd=None
            ),
        ]
        self.assertEqual(
            [r.domain for r in dns.next_renewals(recs, TODAY)], ["a.com", "b.com"]
        )
        self.assertEqual(dns.annual_cost_usd(recs), 12.0)


def event(**kw):
    base = dict(
        event_id="e1",
        model="m1",
        effort="high",
        benchmark="bench",
        benchmark_version="v2",
        value=0.5,
        source_kind="aa",
        source_url="https://example.invalid",
        source_date="2026-12-20",
        ingested_at=datetime(2026, 12, 21, tzinfo=timezone.utc),
    )
    base.update(kw)
    return mel.MeasurementEvent(**base)


class ModelEventLogTest(unittest.TestCase):
    def test_provenance_required(self):
        log = mel.EventLog()
        with self.assertRaises(ValueError):
            log.append(event(source_url=""))
        with self.assertRaises(ValueError):
            log.append(event(source_kind="rumor"))

    def test_append_only(self):
        log = mel.EventLog()
        log.append(event())
        log.append(event())  # identical re-ingest is idempotent
        with self.assertRaises(ValueError):
            log.append(event(value=0.9))  # same id, different content

    def test_current_view_newest_wins_history_kept(self):
        log = mel.EventLog()
        log.append(event())
        log.append(
            event(
                event_id="e2",
                value=0.7,
                ingested_at=datetime(2026, 12, 23, tzinfo=timezone.utc),
            )
        )
        view = log.current_view()
        self.assertEqual(view[("m1", "high", "bench", "v2")].value, 0.7)
        self.assertEqual(len(log.history("m1", "bench")), 2)

    def test_notes_never_collapsed(self):
        log = mel.EventLog()
        log.add_note(mel.Note("m1", "firstparty-claim", "fast", "2026-12-20"))
        log.add_note(
            mel.Note("m1", "agent-observation", "slow in practice", "2026-12-22")
        )
        self.assertEqual(len(log.notes_for("m1")), 2)
        with self.assertRaises(ValueError):
            log.add_note(mel.Note("m1", "vibes", "x", "2026-12-22"))

    def test_price_bands(self):
        bands = [
            mel.PriceBand("m1", 0, 100_000, 1.0, 2.0),
            mel.PriceBand("m1", 100_001, None, 3.0, 6.0),
        ]
        self.assertEqual(mel.price_for(bands, "m1", 50_000).input_usd_per_mtok, 1.0)
        self.assertEqual(mel.price_for(bands, "m1", 500_000).input_usd_per_mtok, 3.0)
        self.assertIsNone(mel.price_for(bands, "other", 50_000))
        with self.assertRaises(ValueError):
            mel.price_for(bands + [mel.PriceBand("m1", 0, None, 9.0, 9.0)], "m1", 10)


def run(**kw):
    base = dict(
        pool="workhorse",
        effort="high",
        landed=True,
        stalled=False,
        rework=False,
        cost_usd=1.0,
        wall_seconds=600.0,
    )
    base.update(kw)
    return meta.RunOutcome(**base)


class MetaReviewerTest(unittest.TestCase):
    def test_grade_rates(self):
        runs = [
            run(),
            run(landed=False, stalled=True, cost_usd=3.0),
            run(pool="frontier", rework=True),
        ]
        grades = meta.grade(runs, "pool")
        self.assertEqual(grades["workhorse"]["completion_rate"], 0.5)
        self.assertEqual(grades["workhorse"]["stall_rate"], 0.5)
        self.assertEqual(grades["workhorse"]["cost_per_landed_usd"], 4.0)
        self.assertEqual(grades["frontier"]["rework_rate"], 1.0)

    def test_grade_rejects_bad_key(self):
        with self.assertRaises(ValueError):
            meta.grade([run()], "model")

    def test_ledger_audit(self):
        changes = [
            meta.StewardChange("c1", True, 10.0, 10.0),
            meta.StewardChange("c2", False, None, 5.0),
            meta.StewardChange("c3", True, -2.0, 8.0),
        ]
        findings = meta.ledger_audit(changes)
        self.assertNotIn("c1", findings)
        self.assertEqual(len(findings["c2"]), 2)
        self.assertTrue(any("opposite direction" in f for f in findings["c3"]))

    def test_effort_value_flag(self):
        runs = [
            run(effort="high"),
            run(effort="high"),
            run(effort="max", cost_usd=5.0),
            run(effort="max", cost_usd=5.0),
        ]
        flags = meta.effort_value_flags(runs)
        self.assertEqual(len(flags), 1)
        self.assertIn("max buys nothing over high", flags[0])


def pilot_run(arm, **kw):
    base = dict(
        arm=arm,
        task_ref=f"task-{arm}",
        landed=True,
        iterations_to_green=2,
        wall_seconds=900.0,
        pool_burn_usd=1.0,
        quality_note="clean",
    )
    base.update(kw)
    return pilot.PilotRun(**base)


class RoutingPilotTest(unittest.TestCase):
    def test_validate(self):
        good = [pilot_run("A"), pilot_run("B"), pilot_run("C")]
        self.assertEqual(pilot.validate_runs(good), [])
        bad = [pilot_run("A", landed=False, iterations_to_green=None), pilot_run("B")]
        problems = pilot.validate_runs(bad)
        self.assertTrue(any("failure mode" in p for p in problems))
        self.assertTrue(any("arm C" in p for p in problems))

    def test_table_has_five_measures(self):
        table = pilot.comparison_table([pilot_run("C"), pilot_run("A"), pilot_run("B")])
        self.assertIn("| A | yes | 2 | 900 | 1.00 | clean |", table)
        self.assertLess(table.index("| A |"), table.index("| C |"))

    def test_recommendation_workhorse_first(self):
        runs = [pilot_run("A"), pilot_run("B"), pilot_run("C", pool_burn_usd=2.0)]
        self.assertIn("Workhorse first always", pilot.recommended_default(runs))

    def test_recommendation_split_on_workhorse_failure(self):
        runs = [
            pilot_run(
                "A",
                landed=False,
                iterations_to_green=None,
                failure_mode="lost the design thread",
            ),
            pilot_run("B"),
            pilot_run("C"),
        ]
        self.assertIn("Split when", pilot.recommended_default(runs))

    def test_recommendation_no_reliable_arm(self):
        runs = [
            pilot_run(a, landed=False, iterations_to_green=None, failure_mode="blocked")
            for a in "ABC"
        ]
        self.assertIn("rerun the pilot", pilot.recommended_default(runs))


if __name__ == "__main__":
    unittest.main()
