#!/usr/bin/env python3
"""Tests for the repo-universe issue checker (#1651).

All tests run offline against fixtures: the fetch callable is
injected, so no live GitHub access (and no GitHub mutation of any
kind) is needed. The hatch-personal lifecycle test replays, from
fixtures, the exact lifecycle a live probe would drive against the
hatch-personal test issue — created open, edited, then closed — so
the delta semantics are pinned without requiring a live mutation in
routine tests.

Covers the packet's named tests:
- initial baseline (counts only, history not listed as new);
- unchanged second run (empty delta, no state churn beyond last_run);
- new / changed / closed (and reopened) transitions;
- pull-request filtering;
- failed-fetch reporting (explicit ERROR, prior state preserved).
"""

import importlib.util
import json
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
CHECK = HERE / "check_issues.py"

spec = importlib.util.spec_from_file_location("check_issues", CHECK)
check_issues = importlib.util.module_from_spec(spec)
sys.modules["check_issues"] = check_issues
spec.loader.exec_module(check_issues)

INVENTORY = """\
version: 1
overrides:
  dezren39/hatch-personal:
    watch: issues
repos:
  - name: dezren39/hatch-personal
    url: https://github.com/dezren39/hatch-personal
    class: owned
    watch: issues
    sources: [github, census]
  - name: someone/upstream
    url: https://github.com/someone/upstream
    class: upstream-dependency
    watch: inventory-only
    sources: [census]
  - name: developing-today/code
    url: https://github.com/developing-today/code
    class: owned
    watch: issues
    sources: [github, census]
"""

NOW1 = "2026-11-01T00:00:00Z"
NOW2 = "2026-11-01T01:00:00Z"
NOW3 = "2026-11-01T02:00:00Z"


def issue(
    number,
    title="t",
    state="open",
    updated="2026-10-31T00:00:00Z",
    repo="dezren39/hatch-personal",
    pr=False,
):
    raw = {
        "number": number,
        "state": state,
        "title": title,
        "updated_at": updated,
        "html_url": f"https://github.com/{repo}/issues/{number}",
    }
    if pr:
        raw["pull_request"] = {"url": "https://api.github.com/x"}
    return raw


def fetch_from(mapping):
    def fetch(repo):
        entry = mapping[repo]
        if isinstance(entry, Exception):
            raise entry
        return [
            check_issues.normalize_issue(i)
            for i in entry
            if check_issues.normalize_issue(i) is not None
        ]

    return fetch


class InventoryTests(unittest.TestCase):
    def test_only_watch_issues_repos_are_checked(self):
        self.assertEqual(
            check_issues.parse_inventory(INVENTORY),
            ["dezren39/hatch-personal", "developing-today/code"],
        )


class BaselineTests(unittest.TestCase):
    def test_first_run_baselines_with_counts_only(self):
        fixture = {
            "dezren39/hatch-personal": [issue(1), issue(2, state="closed")],
            "developing-today/code": [issue(9)],
        }
        state, lines, had_error = check_issues.run_check(
            INVENTORY, {"version": 1, "repos": {}}, fetch_from(fixture), NOW1
        )
        self.assertFalse(had_error)
        report = "\n".join(lines)
        self.assertIn("baseline: 2 issues recorded (1 open, 1 closed)", report)
        self.assertNotIn("- new:", report)
        self.assertEqual(
            state["repos"]["dezren39/hatch-personal"]["issues"]["1"]["title"], "t"
        )

    def test_second_identical_run_is_empty_and_churn_free(self):
        fixture = {
            "dezren39/hatch-personal": [issue(1)],
            "developing-today/code": [issue(9)],
        }
        state1, _, _ = check_issues.run_check(
            INVENTORY, {"version": 1, "repos": {}}, fetch_from(fixture), NOW1
        )
        state2, lines, _ = check_issues.run_check(
            INVENTORY, state1, fetch_from(fixture), NOW2
        )
        self.assertIn("issues changed: 0", "\n".join(lines))
        self.assertEqual(state1["repos"], state2["repos"])
        self.assertEqual(state2["last_run"], NOW2)


class DeltaTests(unittest.TestCase):
    def test_new_changed_closed_reopened(self):
        base = {
            "dezren39/hatch-personal": [
                issue(1, title="stays"),
                issue(2, title="will change"),
                issue(3, title="will close"),
                issue(4, title="was closed", state="closed"),
            ],
            "developing-today/code": [],
        }
        state1, _, _ = check_issues.run_check(
            INVENTORY, {"version": 1, "repos": {}}, fetch_from(base), NOW1
        )
        nxt = {
            "dezren39/hatch-personal": [
                issue(1, title="stays"),
                issue(2, title="changed title", updated="2026-11-01T00:30:00Z"),
                issue(
                    3,
                    title="will close",
                    state="closed",
                    updated="2026-11-01T00:30:00Z",
                ),
                issue(
                    4, title="was closed", state="open", updated="2026-11-01T00:30:00Z"
                ),
                issue(5, title="brand new"),
            ],
            "developing-today/code": [],
        }
        _, lines, _ = check_issues.run_check(INVENTORY, state1, fetch_from(nxt), NOW2)
        report = "\n".join(lines)
        self.assertIn("- new: #5 brand new", report)
        self.assertIn("- changed: #2 changed title", report)
        self.assertIn("- closed: #3 will close", report)
        self.assertIn("- reopened: #4 was closed", report)
        self.assertNotIn(
            "#1",
            report.split("## dezren39/hatch-personal")[1]
            .split("## developing-today/code")[0]
            .replace("issues changed", ""),
        )

    def test_pull_requests_are_filtered(self):
        fixture = {
            "dezren39/hatch-personal": [issue(1), issue(2, pr=True)],
            "developing-today/code": [],
        }
        state, _, _ = check_issues.run_check(
            INVENTORY, {"version": 1, "repos": {}}, fetch_from(fixture), NOW1
        )
        self.assertEqual(
            list(state["repos"]["dezren39/hatch-personal"]["issues"]), ["1"]
        )

    def test_failed_fetch_is_explicit_and_preserves_state(self):
        good = {
            "dezren39/hatch-personal": [issue(1)],
            "developing-today/code": [issue(9)],
        }
        state1, _, _ = check_issues.run_check(
            INVENTORY, {"version": 1, "repos": {}}, fetch_from(good), NOW1
        )
        failing = {
            "dezren39/hatch-personal": check_issues.FetchError("HTTP 503"),
            "developing-today/code": [issue(9), issue(10, title="new in code")],
        }
        state2, lines, had_error = check_issues.run_check(
            INVENTORY, state1, fetch_from(failing), NOW2
        )
        self.assertTrue(had_error)
        self.assertIn("- ERROR: fetch failed: HTTP 503", "\n".join(lines))
        # Prior state for the failed repo is untouched — never an
        # apparent empty repository.
        self.assertEqual(
            state2["repos"]["dezren39/hatch-personal"],
            state1["repos"]["dezren39/hatch-personal"],
        )
        # The healthy repo still advanced.
        self.assertIn("10", state2["repos"]["developing-today/code"]["issues"])


class MainTests(unittest.TestCase):
    def test_cli_fixture_round_trip_and_exit_codes(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            inventory = td / "inv.yaml"
            inventory.write_text(INVENTORY)
            fixture = td / "fixture.json"
            fixture.write_text(
                json.dumps(
                    {"dezren39/hatch-personal": [issue(1)], "developing-today/code": []}
                )
            )
            argv = [
                "--inventory",
                str(inventory),
                "--state-dir",
                str(td / "state"),
                "--fixture",
                str(fixture),
                "--now",
                NOW1,
            ]
            self.assertEqual(check_issues.main(argv), 0)
            self.assertEqual(check_issues.main(argv), 0)  # identical: still 0
            fixture.write_text(
                json.dumps(
                    {
                        "dezren39/hatch-personal": {"error": "boom"},
                        "developing-today/code": [],
                    }
                )
            )
            self.assertEqual(check_issues.main(argv), 1)  # failed fetch: exit 1
            reports = sorted((td / "state").glob("report-*.md"))
            self.assertTrue(reports)
            self.assertTrue(any("ERROR" in r.read_text() for r in reports))


class HatchPersonalLifecycleTests(unittest.TestCase):
    """The test-issue lifecycle, replayed from fixtures (no live writes).

    A live probe would create a test issue in dezren39/hatch-personal,
    edit its title, then close it, checking the delta after each step.
    Routine tests must not mutate GitHub, so the same three upstream
    snapshots are replayed here; the semantics pinned are identical.
    """

    def test_create_edit_close_lifecycle(self):
        repo = "dezren39/hatch-personal"
        empty = {repo: [], "developing-today/code": []}
        state, _, _ = check_issues.run_check(
            INVENTORY, {"version": 1, "repos": {}}, fetch_from(empty), NOW1
        )

        created = {
            repo: [issue(42, title="checker lifecycle probe")],
            "developing-today/code": [],
        }
        state, lines, _ = check_issues.run_check(
            INVENTORY, state, fetch_from(created), NOW2
        )
        self.assertIn("- new: #42 checker lifecycle probe", "\n".join(lines))

        edited = {
            repo: [
                issue(
                    42,
                    title="checker lifecycle probe (edited)",
                    updated="2026-11-01T01:30:00Z",
                )
            ],
            "developing-today/code": [],
        }
        state, lines, _ = check_issues.run_check(
            INVENTORY, state, fetch_from(edited), NOW3
        )
        self.assertIn("- changed: #42", "\n".join(lines))

        closed = {
            repo: [
                issue(
                    42,
                    title="checker lifecycle probe (edited)",
                    state="closed",
                    updated="2026-11-01T01:45:00Z",
                )
            ],
            "developing-today/code": [],
        }
        _, lines, _ = check_issues.run_check(
            INVENTORY, state, fetch_from(closed), "2026-11-01T03:00:00Z"
        )
        self.assertIn("- closed: #42", "\n".join(lines))


class WrongShapeTests(unittest.TestCase):
    """Valid JSON with the wrong shape becomes per-repo ERRORs (#6652).

    Each case here crashed the checker with an unhandled TypeError /
    AttributeError before the fix — one poison entry took down every
    repo's delta for the run, and persisted poison re-crashed daily.
    """

    def fixture_fetch(self, fixture):
        return lambda repo: check_issues.fetch_issues_fixture(repo, fixture)

    def test_fixture_entry_object_without_error_is_a_fetch_error(self):
        fixture = {
            "dezren39/hatch-personal": {"number": 1},
            "developing-today/code": [issue(9)],
        }
        state, lines, had_error = check_issues.run_check(
            INVENTORY, {"version": 1, "repos": {}}, self.fixture_fetch(fixture), NOW1
        )
        self.assertTrue(had_error)
        report = "\n".join(lines)
        self.assertIn("- ERROR: fetch failed:", report)
        # The healthy repo was still checked and baselined.
        self.assertIn("baseline: 1 issues recorded", report)
        self.assertNotIn("dezren39/hatch-personal", state["repos"])

    def test_fixture_entry_list_with_scalar_item_is_a_fetch_error(self):
        fixture = {"dezren39/hatch-personal": [123], "developing-today/code": []}
        _, lines, had_error = check_issues.run_check(
            INVENTORY, {"version": 1, "repos": {}}, self.fixture_fetch(fixture), NOW1
        )
        self.assertTrue(had_error)
        self.assertIn("not a JSON object", "\n".join(lines))

    def test_fixture_top_level_list_is_a_fetch_error(self):
        with self.assertRaises(check_issues.FetchError):
            check_issues.fetch_issues_fixture("dezren39/hatch-personal", [1, 2])

    def test_state_top_level_list_is_a_named_load_error(self):
        with self.assertRaises(check_issues.FetchError):
            check_issues.run_check(INVENTORY, [], fetch_from({}), NOW1)
        with self.assertRaises(check_issues.FetchError):
            check_issues.run_check(INVENTORY, {"repos": []}, fetch_from({}), NOW1)

    def test_per_repo_state_entry_int_is_reported_and_preserved(self):
        good = {
            "dezren39/hatch-personal": [issue(1)],
            "developing-today/code": [issue(9)],
        }
        prior = {"version": 1, "repos": {"dezren39/hatch-personal": 123}}
        state, lines, had_error = check_issues.run_check(
            INVENTORY, prior, fetch_from(good), NOW2
        )
        self.assertTrue(had_error)
        self.assertIn("- ERROR: persisted state entry is malformed", "\n".join(lines))
        self.assertEqual(state["repos"]["dezren39/hatch-personal"], 123)
        # The healthy repo still advanced.
        self.assertIn("9", state["repos"]["developing-today/code"]["issues"])

    def test_persisted_issue_entry_int_is_reported_and_preserved(self):
        good = {"dezren39/hatch-personal": [issue(1)], "developing-today/code": []}
        prior = {
            "version": 1,
            "repos": {
                "dezren39/hatch-personal": {"watermark": None, "issues": {"1": 123}}
            },
        }
        state, lines, had_error = check_issues.run_check(
            INVENTORY, prior, fetch_from(good), NOW2
        )
        self.assertTrue(had_error)
        self.assertIn("- ERROR: persisted state entry is malformed", "\n".join(lines))
        self.assertEqual(state["repos"]["dezren39/hatch-personal"]["issues"]["1"], 123)

    def test_fixture_entry_empty_object_is_a_fetch_error(self):
        # #6757: a fieldless object passed the #6652 entry guard and
        # became a phantom issue persisted under the key "None".
        fixture = {"dezren39/hatch-personal": [{}], "developing-today/code": [issue(9)]}
        state, lines, had_error = check_issues.run_check(
            INVENTORY, {"version": 1, "repos": {}}, self.fixture_fetch(fixture), NOW1
        )
        self.assertTrue(had_error)
        report = "\n".join(lines)
        self.assertIn("- ERROR: fetch failed:", report)
        self.assertIn("issue field 'number' is not an int", report)
        self.assertNotIn("#None", report)
        self.assertIn("baseline: 1 issues recorded", report)
        self.assertNotIn("dezren39/hatch-personal", state["repos"])

    def test_fixture_string_number_alongside_int_is_a_fetch_error(self):
        # #6757: a string number used to reach sorted() in the report
        # and crash the whole run with a TypeError.
        string_numbered = {
            "number": "5",
            "state": "open",
            "title": "x",
            "updated_at": "2026-10-31T00:00:00Z",
            "html_url": "https://github.com/x/issues/5",
        }
        fixture = {
            "dezren39/hatch-personal": [string_numbered, issue(2)],
            "developing-today/code": [issue(9)],
        }
        prior = {
            "version": 1,
            "repos": {
                "dezren39/hatch-personal": {
                    "watermark": None,
                    "issues": {"1": check_issues.normalize_issue(issue(1))},
                }
            },
        }
        state, lines, had_error = check_issues.run_check(
            INVENTORY, prior, self.fixture_fetch(fixture), NOW2
        )
        self.assertTrue(had_error)
        self.assertIn("- ERROR: fetch failed:", "\n".join(lines))
        # The poisoned repo's prior state is left untouched.
        self.assertEqual(
            state["repos"]["dezren39/hatch-personal"],
            prior["repos"]["dezren39/hatch-personal"],
        )

    def test_normalize_rejects_wrong_typed_fields(self):
        # #6757: oracle is the GitHub issues API shape — number is an
        # int (not bool/str/list); the other fields are strings.
        for bad in (
            {"number": True},
            {"number": [1]},
            {"number": 1.5},
            {"number": 1, "state": None},
            {"number": 1, "state": "open", "title": 7},
        ):
            raw = issue(1)
            raw.update(bad)
            with self.assertRaises(check_issues.FetchError, msg=repr(bad)):
                check_issues.normalize_issue(raw)

    def test_persisted_issue_entry_empty_object_is_reported(self):
        # #6757: a field-missing persisted entry passed _valid_prior_entry
        # and re-crashed diff_repo with KeyError on every daily run.
        good = {"dezren39/hatch-personal": [issue(2)], "developing-today/code": []}
        prior = {
            "version": 1,
            "repos": {
                "dezren39/hatch-personal": {"watermark": None, "issues": {"2": {}}}
            },
        }
        state, lines, had_error = check_issues.run_check(
            INVENTORY, prior, fetch_from(good), NOW2
        )
        self.assertTrue(had_error)
        self.assertIn("- ERROR: persisted state entry is malformed", "\n".join(lines))
        self.assertEqual(state["repos"]["dezren39/hatch-personal"]["issues"]["2"], {})

    def test_main_with_wrong_shape_state_file_exits_named_error(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            inventory = td / "inv.yaml"
            inventory.write_text(INVENTORY)
            state_dir = td / "state"
            state_dir.mkdir()
            (state_dir / "state.json").write_text("[1, 2, 3]")
            argv = [
                "--inventory",
                str(inventory),
                "--state-dir",
                str(state_dir),
                "--fixture",
                str(td / "fixture.json"),
                "--now",
                NOW1,
            ]
            (td / "fixture.json").write_text(json.dumps({}))
            self.assertEqual(check_issues.main(argv), 2)
            # No report written, poison state file untouched.
            self.assertFalse(list(state_dir.glob("report-*.md")))
            self.assertEqual((state_dir / "state.json").read_text(), "[1, 2, 3]")


class FetchIssuesGhPagination(unittest.TestCase):
    """#23346: multi-page gh output must retain every page's issues."""

    def _issue(self, n):
        return {
            "number": n,
            "state": "open",
            "title": f"t{n}",
            "updated_at": NOW1,
            "html_url": f"https://github.com/o/r/issues/{n}",
        }

    def _fetch(self, stdout):
        from unittest.mock import patch
        import subprocess as sp

        done = sp.CompletedProcess(args=[], returncode=0, stdout=stdout, stderr="")
        with patch.object(check_issues.subprocess, "run", return_value=done) as run:
            issues = check_issues.fetch_issues_gh("o/r")
        argv = run.call_args[0][0]
        self.assertIn("--paginate", argv)
        self.assertIn("--slurp", argv)
        return issues

    def test_multiple_pages_all_retained(self):
        # --slurp shape: one outer array wrapping each page array.
        stdout = json.dumps(
            [
                [self._issue(1), self._issue(2)],
                [self._issue(3)],
                [{**self._issue(4), "pull_request": {}}],
            ]
        )
        self.assertEqual([i["number"] for i in self._fetch(stdout)], [1, 2, 3])

    def test_single_page_and_empty(self):
        self.assertEqual(
            [i["number"] for i in self._fetch(json.dumps([[self._issue(1)]]))], [1]
        )
        self.assertEqual(self._fetch(json.dumps([[]])), [])

    def test_unparseable_still_fetch_error(self):
        from unittest.mock import patch
        import subprocess as sp

        done = sp.CompletedProcess(args=[], returncode=0, stdout="[][]", stderr="")
        with patch.object(check_issues.subprocess, "run", return_value=done):
            with self.assertRaises(check_issues.FetchError):
                check_issues.fetch_issues_gh("o/r")


class BoundaryTests23925(unittest.TestCase):
    """#23925: --now validation, unreadable inputs, vacuous inventory."""

    def _argv(self, td, inventory_text=INVENTORY, now=NOW1, fixture=None):
        td = Path(td)
        inventory = td / "inv.yaml"
        inventory.write_text(inventory_text)
        fixture_path = td / "fixture.json"
        fixture_path.write_text(
            json.dumps(
                fixture
                if fixture is not None
                else {"dezren39/hatch-personal": [], "developing-today/code": []}
            )
        )
        return [
            "--inventory",
            str(inventory),
            "--state-dir",
            str(td / "state"),
            "--fixture",
            str(fixture_path),
            "--now",
            now,
        ]

    def test_garbage_and_future_now_exit_2_without_writes(self):
        import tempfile

        for bad in (
            "garbage",
            "2999-01-01T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-11-01 00:00:00",
            "",
        ):
            with tempfile.TemporaryDirectory() as td:
                self.assertEqual(check_issues.main(self._argv(td, now=bad)), 2, bad)
                self.assertFalse((Path(td) / "state").exists(), bad)

    def test_missing_inventory_and_fixture_exit_2_not_traceback(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            argv = self._argv(td)
            argv[1] = str(Path(td) / "missing.yaml")
            self.assertEqual(check_issues.main(argv), 2)
            argv = self._argv(td)
            argv[5] = str(Path(td) / "missing.json")
            self.assertEqual(check_issues.main(argv), 2)
            self.assertFalse((Path(td) / "state").exists())

    def test_empty_inventory_refuses_vacuous_pass(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            argv = self._argv(td, inventory_text="", fixture={})
            self.assertEqual(check_issues.main(argv), 2)
            self.assertFalse(list((Path(td) / "state").glob("report-*.md")))


class BoundaryTests23976(unittest.TestCase):
    """#23976: duplicate options are usage errors, not last-won."""

    def test_duplicate_options_exit_2_without_writes(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            argv = BoundaryTests23925()._argv(td)
            for dup in (
                ["--inventory", argv[1]],
                ["--now", NOW1],
                ["--state-dir", str(Path(td) / "other")],
                ["--fixture", argv[5]],
            ):
                with self.assertRaises(SystemExit) as ctx:
                    check_issues.main(argv + dup)
                self.assertEqual(ctx.exception.code, 2, dup)
            self.assertFalse((Path(td) / "state").exists())

    def test_abbreviated_option_is_usage_error(self):
        with self.assertRaises(SystemExit) as ctx:
            check_issues.main(["--invent", "x.yaml"])
        self.assertEqual(ctx.exception.code, 2)


class WriteGuardTests24105(unittest.TestCase):
    """#24105: state-dir mkdir and report/state writes are named
    exit-2 errors, never tracebacks."""

    def test_state_dir_under_a_file_exits_2(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            argv = BoundaryTests23925()._argv(td)
            blocker = Path(td) / "blocker"
            blocker.write_text("not a dir")
            argv[3] = str(blocker / "state")
            self.assertEqual(check_issues.main(argv), 2)

    def test_unwritable_state_write_exits_2(self):
        import tempfile
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as td:
            argv = BoundaryTests23925()._argv(td)
            real_write = Path.write_text

            def flaky(self, *a, **kw):
                if self.name == "state.json":
                    raise OSError("disk full (test)")
                return real_write(self, *a, **kw)

            with patch.object(Path, "write_text", flaky):
                self.assertEqual(check_issues.main(argv), 2)


class InventoryValidationTests24104(unittest.TestCase):
    """#24104: bogus override/repo class/watch and duplicate
    overrides are named FetchErrors, never silent last-won."""

    def _inv(self, overrides="", repo_lines="    class: owned\n    watch: issues\n"):
        return (
            "version: 1\noverrides:\n"
            + overrides
            + "repos:\n  - name: acme/widgets\n"
            + repo_lines
        )

    def test_bogus_override_watch_rejected(self):
        inv = self._inv("  acme/widgets:\n    watch: bogus-watch\n")
        with self.assertRaises(check_issues.FetchError):
            check_issues.parse_inventory(inv)

    def test_bogus_override_class_rejected(self):
        inv = self._inv("  acme/widgets:\n    class: bogus-class\n")
        with self.assertRaises(check_issues.FetchError):
            check_issues.parse_inventory(inv)

    def test_duplicate_override_header_rejected(self):
        inv = self._inv(
            "  acme/widgets:\n    watch: inventory-only\n"
            "  acme/widgets:\n    watch: issues\n"
        )
        with self.assertRaises(check_issues.FetchError):
            check_issues.parse_inventory(inv)

    def test_duplicate_override_key_rejected(self):
        inv = self._inv(
            "  acme/widgets:\n    watch: issues\n    watch: inventory-only\n"
        )
        with self.assertRaises(check_issues.FetchError):
            check_issues.parse_inventory(inv)

    def test_bogus_repo_watch_and_duplicate_repo_key_rejected(self):
        with self.assertRaises(check_issues.FetchError):
            check_issues.parse_inventory(self._inv(repo_lines="    watch: sometimes\n"))
        with self.assertRaises(check_issues.FetchError):
            check_issues.parse_inventory(
                self._inv(repo_lines="    watch: issues\n    watch: issues\n")
            )

    def test_duplicate_repo_entry_rejected(self):
        # #24140: duplicate repos: entries double-watched silently.
        for second in ("acme/widgets", "Acme/Widgets"):
            inv = self._inv() + (
                f"  - name: {second}\n    class: fork\n    watch: issues\n"
            )
            with self.assertRaises(check_issues.FetchError, msg=second):
                check_issues.parse_inventory(inv)

    def test_valid_override_still_wins(self):
        inv = self._inv("  acme/widgets:\n    watch: inventory-only\n")
        self.assertEqual(check_issues.parse_inventory(inv), [])


class OverrideCaseTests24174(unittest.TestCase):
    """#24174: case-mismatched override wins; case-variant
    duplicate overrides rejected."""

    def test_case_mismatched_override_unwatches(self):
        inv = (
            "overrides:\n  Acme/Widgets:\n    watch: inventory-only\n"
            "repos:\n  - name: acme/widgets\n"
            "    class: owned\n    watch: issues\n"
        )
        self.assertEqual(check_issues.parse_inventory(inv), [])

    def test_case_variant_duplicate_override_rejected(self):
        inv = (
            "overrides:\n  a/b:\n    watch: issues\n"
            "  A/B:\n    watch: inventory-only\n"
            "repos:\n  - name: a/b\n    watch: issues\n"
        )
        with self.assertRaises(check_issues.FetchError):
            check_issues.parse_inventory(inv)


class PriorStateCaseTests24195(unittest.TestCase):
    """#24195: persisted-state lookup is case-insensitive; an
    inventory case change must not re-baseline and drop the delta,
    and state must not accumulate case-variant duplicate keys."""

    INV = "repos:\n  - name: Owner/Repo\n    class: owned\n    watch: issues\n"

    def _prior(self, key="owner/repo"):
        entry = {
            "watermark": None,
            "issues": {"1": check_issues.normalize_issue(issue(1, repo="Owner/Repo"))},
        }
        return {"version": 1, "repos": {key: entry}}

    def test_case_changed_spelling_reports_delta_not_baseline(self):
        fetch = fetch_from(
            {
                "Owner/Repo": [
                    issue(1, repo="Owner/Repo"),
                    issue(2, "new", repo="Owner/Repo"),
                ]
            }
        )
        state, lines, had_error = check_issues.run_check(
            self.INV, self._prior(), fetch, NOW2
        )
        self.assertFalse(had_error)
        report = "\n".join(lines)
        self.assertIn("- new: #2 new", report)
        self.assertNotIn("baseline:", report)
        # Migrated to the current spelling; no stale duplicate key.
        self.assertEqual(list(state["repos"]), ["Owner/Repo"])

    def test_case_variant_duplicate_state_keys_fail_closed(self):
        prior = self._prior()
        prior["repos"]["Owner/Repo"] = dict(prior["repos"]["owner/repo"])
        fetch = fetch_from({"Owner/Repo": [issue(1, repo="Owner/Repo")]})
        state, lines, had_error = check_issues.run_check(self.INV, prior, fetch, NOW2)
        self.assertTrue(had_error)
        self.assertIn("case-variant duplicate", "\n".join(lines))
        self.assertEqual(sorted(state["repos"]), ["Owner/Repo", "owner/repo"])


class FixtureCaseTests24221(unittest.TestCase):
    """#24221: fixture lookup is case-insensitive; case-variant
    duplicate fixture keys fail closed."""

    def test_case_variant_inventory_spelling_finds_fixture(self):
        got = check_issues.fetch_issues_fixture(
            "Owner/Repo", {"owner/repo": [issue(1, repo="owner/repo")]}
        )
        self.assertEqual([i["number"] for i in got], [1])

    def test_case_variant_duplicate_fixture_keys_rejected(self):
        with self.assertRaises(check_issues.FetchError):
            check_issues.fetch_issues_fixture(
                "owner/repo", {"owner/repo": [], "Owner/Repo": []}
            )

    def test_absent_repo_still_fetch_error(self):
        with self.assertRaises(check_issues.FetchError):
            check_issues.fetch_issues_fixture("a/b", {"c/d": []})


class DuplicateNumberTests24224(unittest.TestCase):
    """#24224: duplicate issue numbers in one fetch fail closed
    instead of silently last-winning."""

    def test_diff_repo_rejects_duplicates(self):
        cur = [
            check_issues.normalize_issue(issue(1)),
            check_issues.normalize_issue(issue(1, state="closed")),
        ]
        with self.assertRaises(check_issues.FetchError):
            check_issues.diff_repo(None, cur)

    def test_run_check_reports_error_and_preserves_prior(self):
        inv = "repos:\n  - name: a/b\n    class: owned\n    watch: issues\n"
        prior_entry = {
            "watermark": None,
            "issues": {"1": check_issues.normalize_issue(issue(1, repo="a/b"))},
        }
        prior = {"version": 1, "repos": {"a/b": prior_entry}}
        fetch = fetch_from(
            {"a/b": [issue(1, repo="a/b"), issue(1, state="closed", repo="a/b")]}
        )
        state, lines, had_error = check_issues.run_check(inv, prior, fetch, NOW2)
        self.assertTrue(had_error)
        self.assertIn("duplicate issue number #1", "\n".join(lines))
        self.assertEqual(state["repos"]["a/b"], prior_entry)


if __name__ == "__main__":
    unittest.main()
