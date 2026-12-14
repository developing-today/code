"""Tests for scripts/change_ledger.py.

Oracle: issue #1339's change-event ledger spec (epic #1334, criterion 3)
— "a config change with no ledger event is a defect" — plus the
operator-script argument contract (#3352): the whole command line is
declared, anything unaccounted for is a usage error (exit 2).

Run: python3 scripts/test_change_ledger.py
"""

import itertools
import json
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import change_ledger as cl


def write(path, text):
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)


def changes_doc(changes, since="2026-10-27", until="2026-11-23"):
    return {
        "config": ".opencode/opencode.jsonc",
        "window": {"since": since, "until": until},
        "changes": changes,
    }


def change(pr=None, sha=None, date="2026-11-20T00:00:00Z", title="config change"):
    entry = {"date": date, "title": title}
    if pr is not None:
        entry["pr"] = pr
    if sha is not None:
        entry["sha"] = sha
    return entry


def event(change, **overrides):
    base = {
        "timestamp": "2026-11-20T01:00:00Z",
        "pool": "workhorse",
        "change": change,
        "rationale": "burn down the refilled window before reset",
        "expected_effect": "workhorse absorbs the next hours of work",
        "window": "7d, reset 2026-11-25T13:00-06:00",
        "before_snapshot": {"workhorse": {"remaining_pct": 62}},
    }
    base.update(overrides)
    return base


class CorrelateTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.ledger = os.path.join(self.tmp.name, "ledger.md")
        self.changes = os.path.join(self.tmp.name, "changes.json")

    def tearDown(self):
        self.tmp.cleanup()

    def run_correlate(self, changes):
        write(
            self.ledger,
            "\n".join(
                [
                    "# Pool change-event ledger",
                    "## 2026-11-20T09:00Z — no-change — first read",
                    '- Pools before: {"workhorse": {"remaining_pct": 62}}',
                    "## 2026-11-20T11:00Z — no-change — second read",
                    '- Pools before: {"workhorse": {"remaining_pct": 57}}',
                ]
            ),
        )
        write(self.changes, json.dumps(changes_doc(changes)))
        return cl.correlate(self.ledger, self.changes)

    def test_single_change_between_observations_is_review_candidate(self):
        # Oracle: exactly one dated config change falls between the two
        # fixture snapshots, so the prior snapshot can be surfaced for review.
        report = self.run_correlate([change(pr=13838, date="2026-11-20T10:00:00Z")])
        self.assertEqual(report["unique_interval_count"], 1)
        candidate = report["unique_interval_candidates"][0]
        self.assertEqual(candidate["change"]["pr"], 13838)
        self.assertEqual(candidate["before_line"], 2)
        self.assertEqual(candidate["after_line"], 4)
        self.assertEqual(
            candidate["before_snapshot"]["markdown"],
            '{"workhorse": {"remaining_pct": 62}}',
        )
        self.assertTrue(candidate["review_required"])

    def test_malformed_jsonl_event_is_reported(self):
        # Oracle: a malformed input event is surfaced with its source line,
        # never silently treated as a valid observation.
        self.ledger = os.path.join(self.tmp.name, "ledger.jsonl")
        write(self.ledger, "not-json\n{}\n")
        write(self.changes, json.dumps(changes_doc([])))
        report = cl.correlate(self.ledger, self.changes)
        self.assertEqual(report["ledger"]["format"], "jsonl")
        self.assertEqual(report["invalid_events"][0]["line"], 1)
        self.assertIn("Expecting value", report["invalid_events"][0]["error"])

    def test_change_without_date_is_reported_as_undated(self):
        # Oracle: a change without a timestamp cannot be bracketed and is
        # returned explicitly instead of silently dropping from the count.
        report = self.run_correlate([{"pr": 13838}])
        self.assertEqual(report["dated_changes"], 0)
        self.assertEqual(report["undated_changes"], [{"pr": 13838}])

    def test_date_only_change_is_unbracketed_without_timezone_error(self):
        # Oracle: a date-only ISO value normalizes to UTC midnight and is
        # reported as unbracketed when the first snapshot is later that day.
        report = self.run_correlate([change(pr=13838, date="2026-11-20")])
        self.assertEqual(report["dated_changes"], 1)
        self.assertEqual(report["unique_interval_count"], 0)
        self.assertEqual(len(report["unbracketed_changes"]), 1)

    def test_multiple_changes_between_observations_are_not_candidates(self):
        # Oracle: two changes in one snapshot interval cannot be assigned a
        # single before snapshot without guessing which change it describes.
        report = self.run_correlate(
            [
                change(pr=13838, date="2026-11-20T09:30:00Z"),
                change(pr=13839, date="2026-11-20T10:30:00Z"),
            ]
        )
        self.assertEqual(report["unique_interval_count"], 0)
        self.assertEqual(len(report["ambiguous_intervals"]), 2)
        self.assertEqual(report["ambiguous_intervals"][0]["changes_in_interval"], 2)


class CheckTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.ledger = os.path.join(self.tmp.name, "ledger.jsonl")
        self.changes = os.path.join(self.tmp.name, "changes.json")

    def tearDown(self):
        self.tmp.cleanup()

    def run_check(self):
        return cl.check(self.ledger, self.changes)

    def test_pr_link_match_passes(self):
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(
            self.ledger,
            json.dumps(event("https://github.com/developing-today/code/pull/13838"))
            + "\n",
        )
        report = self.run_check()
        self.assertEqual(report["matched"], 1)
        self.assertEqual(report["unmatched"], [])
        self.assertEqual(report["defects"], [])
        self.assertEqual(report["exit_code"], 0)

    def test_markdown_events_with_second_precision_timestamps_stay_separate(self):
        # Oracle: each dated configuration change has its own complete ledger event;
        # the checker must match both PRs rather than merging their Change fields.
        self.ledger = os.path.join(self.tmp.name, "ledger.md")
        write(
            self.changes,
            json.dumps(
                changes_doc(
                    [
                        change(pr=13838, date="2026-11-20T10:00:00Z"),
                        change(pr=13839, date="2026-11-20T11:00:00Z"),
                    ]
                )
            ),
        )
        write(
            self.ledger,
            "\n".join(
                [
                    "## 2026-11-20T09:00:01Z — no-change — first snapshot",
                    '- Pools before: {"workhorse": {"remaining_pct": 62}}',
                    "## 2026-11-20T10:00:01Z — change — first config change",
                    "- Pools before: captured before PR 13838",
                    "- Change: PR #13838",
                    "- Rationale: first change rationale",
                    "- Expected effect: first effect",
                    "- Review-by: 2026-11-20T10:30Z",
                    "## 2026-11-20T11:00:01Z — change — second config change",
                    "- Pools before: captured before PR 13839",
                    "- Change: PR #13839",
                    "- Rationale: second change rationale",
                    "- Expected effect: second effect",
                    "- Review-by: 2026-11-20T11:30Z",
                ]
            )
            + "\n",
        )
        report = self.run_check()
        self.assertEqual(report["matched"], 2)
        self.assertEqual(
            [item["change"]["pr"] for item in report["matches"]], [13838, 13839]
        )
        self.assertEqual(report["defects"], [])
        self.assertEqual(report["exit_code"], 0)

    def test_hash_ref_and_pull_path_match(self):
        write(
            self.changes, json.dumps(changes_doc([change(pr=13838), change(pr=13784)]))
        )
        write(
            self.ledger,
            "\n".join(
                [
                    json.dumps(event("PR #13838")),
                    json.dumps(
                        event("https://github.com/developing-today/code/pull/13784")
                    ),
                ]
            )
            + "\n",
        )
        report = self.run_check()
        self.assertEqual(report["matched"], 2)
        self.assertEqual(report["exit_code"], 0)

    def test_unmatched_change_is_a_defect(self):
        write(
            self.changes, json.dumps(changes_doc([change(pr=13838), change(pr=13784)]))
        )
        write(self.ledger, json.dumps(event("PR #13838")) + "\n")
        report = self.run_check()
        self.assertEqual(report["matched"], 1)
        self.assertEqual(len(report["unmatched"]), 1)
        self.assertEqual(report["unmatched"][0]["pr"], 13784)
        self.assertEqual(report["exit_code"], 1)

    def test_non_object_change_entry_is_reported_as_defect(self):
        # Oracle: malformed changes input is rejected as a reportable defect,
        # not raised as an uncaught AttributeError while checking the ledger.
        write(self.changes, json.dumps(changes_doc([None])))
        write(self.ledger, "")

        report = self.run_check()

        self.assertEqual(report["total_changes"], 1)
        self.assertEqual(report["matched"], 0)
        self.assertEqual(report["unmatched"], [])
        self.assertEqual(report["defects"][0]["kind"], "malformed_change")
        self.assertEqual(report["defects"][0]["entry"], 1)
        self.assertEqual(report["exit_code"], 1)

    def test_unhashable_change_references_are_reported_without_losing_valid_sibling(
        self,
    ):
        # Oracle: malformed reference values become entry-specific defects,
        # while a valid sibling still matches its ledger event.
        malformed_pr_list = change(pr=[])
        malformed_pr_object = change(pr={"invalid": "value"})
        malformed_sha_list = change(sha=["invalid"])
        malformed_sha_object = change(sha={"invalid": "value"})
        valid = change(pr=13838)
        write(
            self.changes,
            json.dumps(
                changes_doc(
                    [
                        malformed_pr_list,
                        malformed_pr_object,
                        malformed_sha_list,
                        malformed_sha_object,
                        valid,
                    ]
                )
            ),
        )
        write(self.ledger, json.dumps(event("PR #13838")) + "\n")

        report = self.run_check()

        self.assertEqual(report["total_changes"], 5)
        self.assertEqual(report["matched"], 1)
        self.assertEqual(report["matches"][0]["change"], valid)
        self.assertEqual(report["unmatched"], [])
        self.assertEqual(
            [(defect["entry"], defect["field"]) for defect in report["defects"]],
            [(1, "pr"), (2, "pr"), (3, "sha"), (4, "sha")],
        )
        self.assertEqual(report["exit_code"], 1)

    def test_duplicate_events_match_once(self):
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(
            self.ledger,
            "\n".join(
                [
                    json.dumps(event("PR #13838")),
                    json.dumps(
                        event(
                            "PR #13838",
                            timestamp="2026-11-21T01:00:00Z",
                            outcome="burn shifted as expected",
                        )
                    ),
                ]
            )
            + "\n",
        )
        report = self.run_check()
        self.assertEqual(report["matched"], 1)
        self.assertEqual(report["exit_code"], 0)

    def test_event_missing_before_snapshot_is_a_defect(self):
        bad = event("PR #13838")
        del bad["before_snapshot"]
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(self.ledger, json.dumps(bad) + "\n")
        report = self.run_check()
        self.assertEqual(report["exit_code"], 1)
        self.assertTrue(
            any(d["kind"] == "missing_before_snapshot" for d in report["defects"])
        )

    def test_event_with_empty_before_snapshot_is_a_defect(self):
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(self.ledger, json.dumps(event("PR #13838", before_snapshot={})) + "\n")
        report = self.run_check()
        self.assertEqual(report["exit_code"], 1)
        self.assertTrue(
            any(d["kind"] == "missing_before_snapshot" for d in report["defects"])
        )

    def test_event_missing_expected_effect_is_a_defect(self):
        bad = event("PR #13838")
        del bad["expected_effect"]
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(self.ledger, json.dumps(bad) + "\n")
        report = self.run_check()
        self.assertEqual(report["exit_code"], 1)
        self.assertTrue(
            any(d["kind"] == "missing_expected_effect" for d in report["defects"])
        )

    def test_malformed_ledger_line_is_a_defect(self):
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(self.ledger, json.dumps(event("PR #13838")) + "\n{not json\n")
        report = self.run_check()
        self.assertEqual(report["exit_code"], 1)
        self.assertTrue(any(d["kind"] == "malformed_event" for d in report["defects"]))

    def test_missing_ledger_file_means_zero_matched(self):
        write(
            self.changes, json.dumps(changes_doc([change(pr=13838), change(pr=13784)]))
        )
        # No ledger file written at all: the ledger does not exist yet.
        report = self.run_check()
        self.assertTrue(report["ledger"]["missing"])
        self.assertEqual(report["matched"], 0)
        self.assertEqual(len(report["unmatched"]), 2)
        self.assertEqual(report["exit_code"], 1)

    def test_missing_ledger_keeps_malformed_references_out_of_unmatched_changes(self):
        # Oracle: malformed change records stay defects when the ledger is absent,
        # while valid records remain visible as unmatched.
        malformed = change(pr=[])
        valid = change(pr=13838)
        write(self.changes, json.dumps(changes_doc([malformed, valid])))

        report = self.run_check()

        self.assertTrue(report["ledger"]["missing"])
        self.assertEqual(report["unmatched"], [valid])
        self.assertEqual(
            [(defect["entry"], defect["field"]) for defect in report["defects"]],
            [(1, "pr")],
        )
        self.assertEqual(report["exit_code"], 1)

    def test_event_for_pr_outside_window_is_noted_not_a_defect(self):
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(
            self.ledger,
            "\n".join(
                [
                    json.dumps(event("PR #13838")),
                    json.dumps(event("PR #13700")),
                ]
            )
            + "\n",
        )
        report = self.run_check()
        self.assertEqual(report["exit_code"], 0)
        self.assertEqual(len(report["outside_window_events"]), 1)

    def test_markdown_ledger_change_matches_prs_with_before_snapshots(self):
        self.ledger = os.path.join(self.tmp.name, "ledger.md")
        write(
            self.changes, json.dumps(changes_doc([change(pr=13838), change(pr=13784)]))
        )
        write(
            self.ledger,
            "\n".join(
                [
                    "# Pool change-event ledger",
                    "",
                    "## 2026-11-20T01:00Z — change — rebalance pool",
                    "- Pools before (fresh quota read 01:00Z): workhorse weekly 62%",
                    "- Change: PR #13838",
                    "- Rationale: move work to the pool with headroom",
                    "- Expected effect: increase workhorse burn before reset",
                    "- Review-by: 2026-11-21",
                    "- Outcome (appended later): measured as expected",
                    "",
                    "## 2026-11-20T02:00Z — change — rebalance second pool",
                    "- Hub snapshot (quota-current.json generatedAt 02:00Z): codex 48%",
                    "- Change: https://github.com/developing-today/code/pull/13784",
                    "- Rationale: keep the reserve drawable",
                    "- Expected effect: avoid crossing the weekly cap",
                    "- Review-by: 2026-11-21",
                ]
            )
            + "\n",
        )

        report = self.run_check()

        self.assertEqual(report["matched"], 2)
        self.assertEqual(report["unmatched"], [])
        self.assertEqual(report["defects"], [])
        self.assertEqual(report["exit_code"], 0)

    def test_markdown_match_report_includes_ledger_line_and_before_snapshot(self):
        self.ledger = os.path.join(self.tmp.name, "ledger.md")
        config_change = change(pr=13838)
        write(self.changes, json.dumps(changes_doc([config_change])))
        write(
            self.ledger,
            "\n".join(
                [
                    "# Pool change-event ledger",
                    "",
                    "## 2026-11-20T01:00Z — change — rebalance pool",
                    "- Pools before (fresh quota read 01:00Z): workhorse weekly 62%",
                    "- Change: PR #13838",
                    "- Rationale: move work to the pool with headroom",
                    "- Expected effect: increase workhorse burn before reset",
                    "- Review-by: 2026-11-21",
                ]
            )
            + "\n",
        )

        report = self.run_check()

        self.assertEqual(
            report["matches"],
            [
                {
                    "change": config_change,
                    "ledger_events": [
                        {
                            "line": 3,
                            "change": "PR #13838",
                            "before_snapshot": {"markdown": "workhorse weekly 62%"},
                        }
                    ],
                }
            ],
        )

    def check_markdown_references(self, reference_text, changes):
        self.ledger = os.path.join(self.tmp.name, "ledger.md")
        write(self.changes, json.dumps(changes_doc(changes)))
        write(
            self.ledger,
            "\n".join(
                [
                    "# Pool change-event ledger",
                    "## 2026-11-20T01:00Z — change — prior PR #99998",
                    "- Pools before: workhorse weekly 62%",
                    "- Change: " + reference_text,
                    "- Rationale: prior PR #99999 informed the decision",
                    "- Expected effect: shift burn before reset",
                    "- Review-by: 2026-11-21",
                ]
            ),
        )
        return self.run_check()

    def test_markdown_change_retains_every_explicit_pr_reference(self):
        # Oracle: each explicitly named config PR has a matching ledger event;
        # a reference in the rationale must not cover another config change.
        report = self.check_markdown_references(
            "PR #13838 and https://github.com/developing-today/code/pull/13784",
            [change(pr=13838), change(pr=13784), change(pr=99999)],
        )
        self.assertEqual(report["matched"], 2)
        self.assertEqual(report["unmatched"], [change(pr=99999)])
        self.assertEqual(report["outside_window_events"], [])
        self.assertEqual(report["defects"], [])

    def test_markdown_mixed_references_are_preserved_under_permutation(self):
        # Oracle: reordering or repeating the same explicit PR/SHA references
        # cannot change coverage, and rationale references never add coverage.
        sha = "cc2708031280a69437749b640f36c8bf14383c16"
        references = ["PR #13838", "pull/13784", "commit " + sha]
        expected_changes = [change(pr=13838), change(pr=13784), change(sha=sha)]
        for ordered in itertools.permutations(references):
            for repeat_first in (False, True):
                refs = list(ordered) + ([ordered[0]] if repeat_first else [])
                with self.subTest(refs=refs):
                    report = self.check_markdown_references(
                        "; ".join(refs), expected_changes
                    )
                    self.assertEqual(report["matched"], 3)
                    self.assertEqual(report["unmatched"], [])
                    self.assertEqual(report["outside_window_events"], [])
                    self.assertEqual(report["defects"], [])
                    self.assertEqual(report["exit_code"], 0)

    def test_markdown_ledger_missing_snapshot_is_a_defect(self):
        self.ledger = os.path.join(self.tmp.name, "ledger.md")
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(
            self.ledger,
            "\n".join(
                [
                    "# Pool change-event ledger",
                    "",
                    "## 2026-11-20T01:00Z — change — rebalance pool",
                    "- Change: PR #13838",
                    "- Rationale: move work to the pool with headroom",
                    "- Expected effect: increase workhorse burn before reset",
                    "- Review-by: 2026-11-21",
                ]
            )
            + "\n",
        )

        report = self.run_check()

        self.assertEqual(report["exit_code"], 1)
        self.assertTrue(
            any(d["kind"] == "missing_before_snapshot" for d in report["defects"])
        )

    def test_markdown_change_without_config_ref_is_defective(self):
        # Oracle: a Markdown config-change event must include a matching PR/SHA
        # and the required fields, rather than silently behaving like no-change.
        self.ledger = os.path.join(self.tmp.name, "ledger.md")
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(
            self.ledger,
            "\n".join(
                [
                    "# Pool change-event ledger",
                    "",
                    "## 2026-11-20T01:00Z — change — manual rebalance",
                    "- Change: rebalanced manually, no PR recorded",
                ]
            )
            + "\n",
        )

        report = self.run_check()

        self.assertEqual(report["matched"], 0)
        kinds = {defect["kind"] for defect in report["defects"]}
        self.assertIn("unmatchable_change", kinds)
        self.assertIn("missing_before_snapshot", kinds)
        self.assertIn("missing_expected_effect", kinds)
        self.assertIn("missing_window", kinds)
        self.assertEqual(report["exit_code"], 1)

    def test_markdown_no_change_does_not_match_a_mentioned_prior_pr(self):
        self.ledger = os.path.join(self.tmp.name, "ledger.md")
        write(self.changes, json.dumps(changes_doc([change(pr=13838)])))
        write(
            self.ledger,
            "\n".join(
                [
                    "# Pool change-event ledger",
                    "",
                    "## 2026-11-20T01:00Z — no-change — thresholds checked",
                    "- Pools before: workhorse weekly 62% (reset 2026-11-25)",
                    "- Change: none; prior run discussed PR #13838 and PR #13784",
                    "- Rationale: no config change was warranted",
                    "- Expected effect: keep current route balance",
                    "- Review-by: 2026-11-21",
                ]
            )
            + "\n",
        )

        report = self.run_check()

        self.assertEqual(report["matched"], 0)
        self.assertEqual(len(report["unmatched"]), 1)
        self.assertEqual(report["defects"], [])

    def test_sha_change_matches_full_sha_reference(self):
        sha = "cc2708031280a69437749b640f36c8bf14383c16"
        write(self.changes, json.dumps(changes_doc([change(sha=sha)])))
        write(self.ledger, json.dumps(event("commit " + sha)) + "\n")
        report = self.run_check()
        self.assertEqual(report["matched"], 1)
        self.assertEqual(report["exit_code"], 0)

    def test_empty_window_passes_vacuously(self):
        write(self.changes, json.dumps(changes_doc([])))
        write(self.ledger, "")
        report = self.run_check()
        self.assertEqual(report["exit_code"], 0)


class CliTests(unittest.TestCase):
    def test_unknown_flag_is_usage_error(self):
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "scripts/change_ledger.py",
                "check",
                "--ledger",
                "x",
                "--changes",
                "y",
                "--nope",
            ],
            cwd=os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."),
            capture_output=True,
            text=True,
        )
        self.assertEqual(proc.returncode, 2)
        self.assertIn("unexpected argument", proc.stderr)

    def test_missing_required_arg_is_usage_error(self):
        proc = subprocess.run(
            [sys.executable, "-I", "scripts/change_ledger.py", "check"],
            cwd=os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."),
            capture_output=True,
            text=True,
        )
        self.assertEqual(proc.returncode, 2)


if __name__ == "__main__":
    unittest.main(verbosity=2)
