"""Lane CY helper tests (#4604 #5685 #6759 #8575)."""

import importlib.util
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod  # dataclass resolution needs registration
    spec.loader.exec_module(mod)
    return mod


hygiene = load("git_hygiene_classify")
bench = load("bench_regression_gate")
telemetry = load("telemetry_rollup")
door = load("one_door_route_audit")


class HygieneTests(unittest.TestCase):
    def test_primary_and_live_are_protected_first(self):
        action, _ = hygiene.classify(
            {"branch": "main", "is_primary": True, "dirty": True, "ahead": 3}
        )
        self.assertEqual(action, "protected")
        action, _ = hygiene.classify(
            {
                "branch": "queue/1",
                "is_live_worktree": True,
                "merged": True,
                "idle_days": 99,
            }
        )
        self.assertEqual(action, "protected")

    def test_dirty_and_divergent_are_flagged_not_handled(self):
        self.assertEqual(
            hygiene.classify({"branch": "a", "dirty": True, "ahead": 1})[0],
            "classify-dirty",
        )
        self.assertEqual(
            hygiene.classify({"branch": "b", "ahead": 2, "behind": 1})[0],
            "flag-divergent",
        )
        self.assertEqual(
            hygiene.classify({"branch": "c", "ahead": 1, "upstream_gone": True})[0],
            "flag-upstream-gone",
        )

    def test_publish_vs_already_published(self):
        self.assertEqual(hygiene.classify({"branch": "a", "ahead": 2})[0], "publish")
        self.assertEqual(
            hygiene.classify({"branch": "a", "ahead": 2, "has_open_pr": True})[0],
            "already-published",
        )

    def test_reap_only_merged_and_idle(self):
        self.assertEqual(
            hygiene.classify({"branch": "a", "merged": True, "idle_days": 14})[0],
            "reap-candidate",
        )
        self.assertEqual(
            hygiene.classify({"branch": "a", "merged": True, "idle_days": 2})[0], "keep"
        )
        self.assertEqual(hygiene.classify({"branch": "a", "idle_days": 99})[0], "keep")

    def test_artifact_cleanup_guards_and_summary(self):
        self.assertTrue(
            hygiene.artifact_cleanup_eligible({"kind": "target", "idle_days": 3})
        )
        self.assertFalse(
            hygiene.artifact_cleanup_eligible(
                {"kind": "target", "idle_days": 30, "is_live_worktree": True}
            )
        )
        self.assertFalse(
            hygiene.artifact_cleanup_eligible({"kind": "src", "idle_days": 30})
        )
        summary = hygiene.summarize(
            [
                {"branch": "a", "ahead": 1},
                {"branch": "b", "ahead": 1, "behind": 1},
                {"branch": "c", "dirty": True},
            ]
        )
        self.assertEqual(
            summary["counts"], {"classify-dirty": 1, "flag-divergent": 1, "publish": 1}
        )
        self.assertEqual(len(summary["flagged"]), 2)


class BenchGateTests(unittest.TestCase):
    def test_regression_beyond_tolerance(self):
        result = bench.evaluate_metric([100] * 5, [120] * 5)
        self.assertEqual(result["verdict"], "regression")
        self.assertAlmostEqual(result["delta_pct"], 20.0)

    def test_within_tolerance_and_noise_floor_pass(self):
        self.assertEqual(bench.evaluate_metric([100] * 5, [104] * 5)["verdict"], "pass")
        # 50% worse but under the absolute noise floor: not a gate fail.
        self.assertEqual(
            bench.evaluate_metric([2] * 5, [3] * 5, noise_floor=5.0)["verdict"], "pass"
        )

    def test_insufficient_and_no_baseline_never_pass(self):
        self.assertEqual(
            bench.evaluate_metric([100] * 2, [100] * 5)["verdict"], "insufficient-data"
        )
        self.assertEqual(bench.evaluate_metric([], [100] * 5)["verdict"], "no-baseline")

    def test_improvement_and_higher_is_better(self):
        self.assertEqual(
            bench.evaluate_metric([100] * 5, [80] * 5)["verdict"], "improvement"
        )
        self.assertEqual(
            bench.evaluate_metric([100] * 5, [80] * 5, lower_is_better=False)[
                "verdict"
            ],
            "regression",
        )

    def test_gate_unknown_when_unjudged_fail_on_regression(self):
        gate = bench.evaluate_gate({"a": [100] * 5}, {"a": [100] * 5, "b": [1] * 5})
        self.assertEqual(gate["gate"], "unknown")
        gate = bench.evaluate_gate(
            {"a": [100] * 5, "gone": [100] * 5}, {"a": [200] * 5}
        )
        self.assertEqual(gate["gate"], "fail")
        self.assertEqual(gate["metrics"]["gone"]["verdict"], "insufficient-data")


def event(eid, ts, value, source="fleet", metric="tasks"):
    return {
        "event_id": eid,
        "source": source,
        "metric": metric,
        "ts": ts,
        "value": value,
    }


class TelemetryTests(unittest.TestCase):
    def test_window_buckets_sum_mean_min_max(self):
        result = telemetry.rollup(
            [event("1", 10, 2), event("2", 20, 4), event("3", 3700, 9)],
            window_seconds=3600,
        )
        self.assertEqual([r["window_start"] for r in result["rows"]], [0, 3600])
        first = result["rows"][0]
        self.assertEqual(
            (first["count"], first["sum"], first["mean"], first["min"], first["max"]),
            (2, 6.0, 3.0, 2.0, 4.0),
        )
        self.assertEqual(result["accounting"]["counted"], 3)

    def test_duplicates_counted_once_and_reported(self):
        result = telemetry.rollup([event("1", 10, 2), event("1", 10, 99)])
        self.assertEqual(result["rows"][0]["sum"], 2.0)
        self.assertEqual(result["accounting"]["duplicates"], 1)

    def test_missing_fields_rejected_with_field_counts(self):
        bad = event("2", 10, 1)
        del bad["metric"]
        result = telemetry.rollup(
            [event("1", 10, 1), bad, event("3", 10, "not-a-number")]
        )
        self.assertEqual(result["accounting"]["rejected"], 2)
        self.assertEqual(
            result["accounting"]["rejected_fields"], {"metric": 1, "value": 1}
        )
        self.assertEqual(result["accounting"]["counted"], 1)

    def test_late_events_excluded_and_counted(self):
        result = telemetry.rollup(
            [event("1", 100, 1), event("2", 5000, 1)], watermark=1000
        )
        self.assertEqual(result["accounting"]["late"], 1)
        self.assertEqual(result["accounting"]["counted"], 1)
        self.assertEqual(result["rows"][0]["window_start"], 3600)

    def test_rows_sorted_by_window_source_metric(self):
        result = telemetry.rollup(
            [
                event("1", 10, 1, source="b", metric="z"),
                event("2", 10, 1, source="a", metric="z"),
                event("3", 10, 1, source="a", metric="a"),
            ]
        )
        self.assertEqual(
            [(r["source"], r["metric"]) for r in result["rows"]],
            [("a", "a"), ("a", "z"), ("b", "z")],
        )


def route(name, capability, home="fleet", **kw):
    return {"name": name, "capability": capability, "home": home, **kw}


class OneDoorTests(unittest.TestCase):
    def test_clean_registry_with_fallback_and_alias(self):
        errors = door.audit_routes(
            [
                route("gh", "github", fallback="gh-direct"),
                route("gh-direct", "github-fallback"),
                route("github", "github", alias_of="gh"),
            ]
        )
        self.assertEqual(errors, [])

    def test_two_doors_for_one_capability_rejected(self):
        errors = door.audit_routes([route("a", "search"), route("b", "search")])
        self.assertEqual(len(errors), 1)
        self.assertIn("two doors", errors[0])

    def test_unowned_and_duplicate_routes_rejected(self):
        errors = door.audit_routes(
            [
                route("a", "search", home=""),
                route("a", "other"),
                {"capability": "x", "home": "fleet"},
            ]
        )
        self.assertTrue(any("unowned door" in e for e in errors))
        self.assertTrue(any("duplicate name" in e for e in errors))
        self.assertTrue(any("missing name" in e for e in errors))

    def test_fallback_unknown_self_and_cycle(self):
        errors = door.audit_routes(
            [
                route("a", "ca", fallback="b"),
                route("b", "cb", fallback="a"),
                route("c", "cc", fallback="c"),
                route("d", "cd", fallback="nope"),
            ]
        )
        self.assertTrue(any("fallback cycle" in e for e in errors))
        self.assertTrue(any("fallback is itself" in e for e in errors))
        self.assertTrue(any("fallback unknown" in e for e in errors))

    def test_alias_must_match_capability_and_exist(self):
        errors = door.audit_routes(
            [
                route("a", "search"),
                route("b", "other", alias_of="a"),
                route("c", "third", alias_of="ghost"),
            ]
        )
        self.assertTrue(any("different capability" in e for e in errors))
        self.assertTrue(any("alias_of unknown" in e for e in errors))


if __name__ == "__main__":
    unittest.main()
