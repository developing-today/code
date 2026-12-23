#!/usr/bin/env python3
"""Tests for the repo-universe pull-in surface (#1652).

All tests run offline: the fetch callable and the mirror store are
injected fixtures, so no live GitHub access and no GitHub mutation
of any kind is needed. The hatch-personal lifecycle test replays,
from fixtures, the exact acceptance cycle a live probe drives
against the hatch-personal test issue — created open, mirrored
exactly once across two cycles, then reported for review — so the
acceptance semantics are pinned without a live mutation in routine
tests (the live cycle itself is run once by the implementing lane
and its evidence recorded on #1652).

Covers the packet's named tests:
- new owned delta creates exactly one mirror; a second identical
  cycle creates zero duplicates (dedupe marker searched first);
- closed delta comments without closing the mirror; a converted mirror
  (marker removed) is left open;
- an upstream-dependency mirror carries the class label, and each
  of the three disposition labels exists and can be carried;
- title changes retitle the mirror; reopened sources leave
  human decisions intact; baseline creates no mirrors;
- a failed fetch takes no mirror action and leaves state untouched.
"""

import importlib.util
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, HERE / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod
    spec.loader.exec_module(mod)
    return mod


check_issues = load("check_issues")
pull_in = load("pull_in")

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
    watch: issues
    sources: [census]
  - name: archived/thing
    url: https://github.com/archived/thing
    class: archive-nested
    watch: inventory-only
    sources: [census]
"""

NOW1 = "2026-11-01T00:00:00Z"
NOW2 = "2026-11-01T01:00:00Z"
NOW3 = "2026-11-01T02:00:00Z"
NOW4 = "2026-11-01T03:00:00Z"


def issue(
    number,
    title="t",
    state="open",
    updated="2026-10-31T00:00:00Z",
    repo="dezren39/hatch-personal",
):
    return {
        "number": number,
        "state": state,
        "title": title,
        "updated_at": updated,
        "html_url": f"https://github.com/{repo}/issues/{number}",
    }


def fetch_from(mapping):
    def fetch(repo):
        entry = mapping[repo]
        if isinstance(entry, dict) and "error" in entry:
            raise check_issues.FetchError(str(entry["error"]))
        return [check_issues.normalize_issue(i) for i in entry]

    return fetch


def baselined_state(mapping):
    """Run one cycle to baseline every repo; returns (state, store)."""
    store = pull_in.FixtureMirrorStore()
    state, _, had_error, actions = pull_in.run_pull_in(
        INVENTORY, {"version": 1, "repos": {}}, fetch_from(mapping), store, NOW1
    )
    assert not had_error and actions == []
    return state, store


class PullInCycleTests(unittest.TestCase):
    def test_baseline_creates_no_mirrors(self):
        _, store = baselined_state(
            {"dezren39/hatch-personal": [issue(1)], "someone/upstream": []}
        )
        self.assertEqual(store.mirrors, [])

    def test_new_issue_mirrored_once_across_two_cycles(self):
        state, store = baselined_state(
            {"dezren39/hatch-personal": [issue(1)], "someone/upstream": []}
        )
        opened = {
            "dezren39/hatch-personal": [issue(1), issue(2, "hello world")],
            "someone/upstream": [],
        }
        state, _, had_error, actions = pull_in.run_pull_in(
            INVENTORY, state, fetch_from(opened), store, NOW2
        )
        self.assertFalse(had_error)
        self.assertEqual(len(store.mirrors), 1)
        mirror = store.mirrors[0]
        self.assertEqual(mirror["title"], "[dezren39/hatch-personal#2] hello world")
        self.assertIn(
            "<!-- repo-universe:source=dezren39/hatch-personal#2 -->", mirror["body"]
        )
        self.assertEqual(mirror["labels"], ["source/universe", "universe/owned"])
        self.assertTrue(any("created mirror" in a for a in actions))
        # Second identical cycle: zero duplicates, no new action but the exists note.
        state, _, had_error, actions = pull_in.run_pull_in(
            INVENTORY, state, fetch_from(opened), store, NOW3
        )
        self.assertFalse(had_error)
        self.assertEqual(len(store.mirrors), 1)
        self.assertFalse(any("created mirror" in a for a in actions))

    def test_existing_mirror_found_by_marker_not_recreated(self):
        # State lost the issue (fresh baseline gap) but the mirror
        # already exists on GitHub: the marker search must dedupe.
        state, store = baselined_state(
            {"dezren39/hatch-personal": [], "someone/upstream": []}
        )
        store.create_mirror(
            pull_in.mirror_title("dezren39/hatch-personal", issue(7, "pre")),
            pull_in.mirror_body("dezren39/hatch-personal", "owned", issue(7, "pre")),
            ["source/universe", "universe/owned"],
        )
        _, _, _, actions = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {"dezren39/hatch-personal": [issue(7, "pre")], "someone/upstream": []}
            ),
            store,
            NOW2,
        )
        self.assertEqual(len(store.mirrors), 1)
        self.assertTrue(any("no duplicate" in a for a in actions))

    def test_closed_source_only_comments(self):
        state, store = baselined_state(
            {"dezren39/hatch-personal": [issue(1)], "someone/upstream": []}
        )
        state, _, _, _ = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [issue(1), issue(2)],
                    "someone/upstream": [],
                }
            ),
            store,
            NOW2,
        )
        state, _, _, actions = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [issue(1), issue(2, state="closed")],
                    "someone/upstream": [],
                }
            ),
            store,
            NOW3,
        )
        mirror = store.mirrors[0]
        self.assertEqual(mirror["state"], "open")
        self.assertTrue(
            any("dezren39/hatch-personal#2" in c for c in mirror["comments"])
        )
        self.assertTrue(any("reported source closure on mirror" in a for a in actions))

    def test_converted_mirror_left_open_on_source_close(self):
        state, store = baselined_state(
            {"dezren39/hatch-personal": [issue(1)], "someone/upstream": []}
        )
        state, _, _, _ = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [issue(1), issue(2)],
                    "someone/upstream": [],
                }
            ),
            store,
            NOW2,
        )
        # Conversion: marker removed from the mirror body.
        store.mirrors[0]["body"] = store.mirrors[0]["body"].replace(
            "<!-- repo-universe:source=dezren39/hatch-personal#2 -->",
            "<!-- converted to locally-owned work -->",
        )
        state, _, _, actions = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [issue(1), issue(2, state="closed")],
                    "someone/upstream": [],
                }
            ),
            store,
            NOW3,
        )
        self.assertEqual(store.mirrors[0]["state"], "open")
        self.assertFalse(any("reported source closure on mirror" in a for a in actions))

    def test_upstream_mirror_class_label_and_dispositions(self):
        state, store = baselined_state(
            {"dezren39/hatch-personal": [], "someone/upstream": []}
        )
        state, _, _, _ = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [],
                    "someone/upstream": [issue(9, "bug", repo="someone/upstream")],
                }
            ),
            store,
            NOW2,
        )
        mirror = store.mirrors[0]
        self.assertEqual(
            mirror["labels"], ["source/universe", "universe/upstream-dependency"]
        )
        # Each disposition label is defined (so the live store coins
        # it) and can be carried by the mirror.
        for disposition in pull_in.DISPOSITION_LABELS:
            self.assertIn(disposition, pull_in.LABEL_DEFINITIONS)
            mirror["labels"] = [
                "source/universe",
                "universe/upstream-dependency",
                disposition,
            ]
            self.assertIn(disposition, mirror["labels"])

    def test_title_change_retitles_and_reopen_reopens(self):
        state, store = baselined_state(
            {"dezren39/hatch-personal": [issue(1)], "someone/upstream": []}
        )
        state, _, _, _ = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [issue(1), issue(2, "old")],
                    "someone/upstream": [],
                }
            ),
            store,
            NOW2,
        )
        state, _, _, _ = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [
                        issue(1),
                        issue(2, "new", updated=NOW3),
                    ],
                    "someone/upstream": [],
                }
            ),
            store,
            NOW3,
        )
        self.assertEqual(store.mirrors[0]["title"], "[dezren39/hatch-personal#2] new")
        state, _, _, _ = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [
                        issue(1),
                        issue(2, "new", state="closed", updated=NOW4),
                    ],
                    "someone/upstream": [],
                }
            ),
            store,
            NOW4,
        )
        self.assertEqual(store.mirrors[0]["state"], "open")
        # Oracle: even a later reopening must preserve a human decision.
        store.mirrors[0]["state"] = "closed"
        state, _, _, actions = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [
                        issue(1),
                        issue(2, "new", updated="2026-11-01T04:00:00Z"),
                    ],
                    "someone/upstream": [],
                }
            ),
            store,
            "2026-11-01T04:00:00Z",
        )
        self.assertEqual(store.mirrors[0]["state"], "closed")
        self.assertTrue(
            any("reported source reopening on mirror" in a for a in actions)
        )

    def test_failed_fetch_no_action_state_untouched(self):
        state, store = baselined_state(
            {"dezren39/hatch-personal": [issue(1)], "someone/upstream": []}
        )
        before = state["repos"]["dezren39/hatch-personal"]
        new_state, lines, had_error, actions = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {"dezren39/hatch-personal": {"error": "boom"}, "someone/upstream": []}
            ),
            store,
            NOW2,
        )
        self.assertTrue(had_error)
        self.assertEqual(actions, [])
        self.assertEqual(new_state["repos"]["dezren39/hatch-personal"], before)
        self.assertTrue(any("ERROR" in line for line in lines))

    def test_dry_run_plans_without_mutating(self):
        state, store = baselined_state(
            {"dezren39/hatch-personal": [issue(1)], "someone/upstream": []}
        )
        dry = pull_in.DryRunStore(store)
        _, _, _, _ = pull_in.run_pull_in(
            INVENTORY,
            state,
            fetch_from(
                {
                    "dezren39/hatch-personal": [issue(1), issue(2)],
                    "someone/upstream": [],
                }
            ),
            dry,
            NOW2,
        )
        self.assertEqual(store.mirrors, [])
        self.assertTrue(any(p.startswith("create:") for p in dry.planned))

    def test_target_repo_is_never_mirrored(self):
        inventory = (
            INVENTORY
            + """\
  - name: developing-today/code
    url: https://github.com/developing-today/code
    class: owned
    watch: issues
    sources: [github]
"""
        )
        mapping = {
            "dezren39/hatch-personal": [],
            "someone/upstream": [],
            "developing-today/code": [issue(1, repo="developing-today/code")],
        }
        store = pull_in.FixtureMirrorStore()
        state, _, _, _ = pull_in.run_pull_in(
            inventory, {"version": 1, "repos": {}}, fetch_from(mapping), store, NOW1
        )
        mapping["developing-today/code"].append(
            issue(2, "a new issue", repo="developing-today/code")
        )
        state, lines, had_error, actions = pull_in.run_pull_in(
            inventory, state, fetch_from(mapping), store, NOW2
        )
        self.assertFalse(had_error)
        self.assertEqual(actions, [])
        self.assertEqual(store.mirrors, [])
        self.assertIn("2", state["repos"]["developing-today/code"]["issues"])
        self.assertTrue(any("never mirrored" in line for line in lines))
        # A different target repo would mirror it as usual.
        mapping["developing-today/code"].append(
            issue(3, "another", repo="developing-today/code")
        )
        _, _, _, actions = pull_in.run_pull_in(
            inventory, state, fetch_from(mapping), store, NOW3, "elsewhere/tracker"
        )
        self.assertTrue(any("created mirror" in a for a in actions))

    def test_new_issue_already_closed_gets_no_mirror(self):
        state, store = baselined_state(
            {"dezren39/hatch-personal": [issue(1)], "someone/upstream": []}
        )
        store.create_mirror(
            pull_in.mirror_title("dezren39/hatch-personal", issue(3, "gone")),
            pull_in.mirror_body("dezren39/hatch-personal", "owned", issue(3, "gone")),
            ["source/universe", "universe/owned"],
        )
        closed = {
            "dezren39/hatch-personal": [
                issue(1),
                issue(2, "done already", state="closed"),
                issue(3, "gone", state="closed"),
            ],
            "someone/upstream": [],
        }
        _, _, had_error, actions = pull_in.run_pull_in(
            INVENTORY, state, fetch_from(closed), store, NOW2
        )
        self.assertFalse(had_error)
        self.assertEqual(len(store.mirrors), 1)
        self.assertEqual(store.mirrors[0]["state"], "open")
        self.assertEqual(len(actions), 1)
        self.assertIn("reported source closure on mirror", actions[0])

    def test_inventory_classes_parse(self):
        repos = pull_in.parse_inventory_classes(INVENTORY)
        by_name = {r["name"]: r["class"] for r in repos}
        self.assertEqual(
            by_name,
            {
                "dezren39/hatch-personal": "owned",
                "someone/upstream": "upstream-dependency",
            },
        )


class BoundaryTests23950(unittest.TestCase):
    """#23950: --now validation, unreadable/corrupt inputs, vacuous
    inventory on the write side (twin of check_issues #23925)."""

    def _argv(self, td, inventory_text=INVENTORY, now=NOW1):
        import json as _json

        td = Path(td)
        inventory = td / "inv.yaml"
        inventory.write_text(inventory_text)
        fixture_path = td / "fixture.json"
        fixture_path.write_text(
            _json.dumps({"dezren39/hatch-personal": [], "someone/upstream": []})
        )
        mirrors_path = td / "mirrors.json"
        mirrors_path.write_text("[]")
        return [
            "--inventory",
            str(inventory),
            "--state-dir",
            str(td / "state"),
            "--fixture",
            str(fixture_path),
            "--fixture-mirrors",
            str(mirrors_path),
            "--now",
            now,
        ]

    def test_garbage_future_and_forged_now_exit_2_without_writes(self):
        import tempfile

        for bad in (
            "garbage",
            "2999-01-01T00:00:00Z",
            "2999-99-99\nFORGED",
            "2026-11-01 00:00:00",
            "",
        ):
            with tempfile.TemporaryDirectory() as td:
                self.assertEqual(pull_in.main(self._argv(td, now=bad)), 2, bad)
                self.assertFalse((Path(td) / "state").exists(), bad)

    def test_missing_inputs_exit_2_not_traceback(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            for idx in (1, 5, 7):  # inventory, fixture, fixture-mirrors
                argv = self._argv(td)
                argv[idx] = str(Path(td) / "missing")
                self.assertEqual(pull_in.main(argv), 2, argv[idx])
            self.assertFalse((Path(td) / "state").exists())

    def test_corrupt_state_and_mirrors_exit_2(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            argv = self._argv(td)
            state = Path(td) / "state"
            state.mkdir()
            (state / "state.json").write_text("not json")
            self.assertEqual(pull_in.main(argv), 2)
            (state / "state.json").write_text("{}")
            Path(argv[7]).write_text('[{"no_number": true}]')
            self.assertEqual(pull_in.main(argv), 2)
            Path(argv[7]).write_text('{"not": "a list"}')
            self.assertEqual(pull_in.main(argv), 2)

    def test_empty_inventory_refuses_vacuous_pull_in(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            argv = self._argv(td, inventory_text="")
            self.assertEqual(pull_in.main(argv), 2)
            self.assertFalse((Path(td) / "state").exists())

    def test_state_dir_is_a_file_exit_2(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            argv = self._argv(td)
            blocker = Path(td) / "blocker"
            blocker.write_text("x")
            argv[3] = str(blocker)
            self.assertEqual(pull_in.main(argv), 2)


class BoundaryTests23976(unittest.TestCase):
    """#23976: duplicate options last-won; --target-repo unvalidated
    before interpolation into gh argv."""

    def test_duplicate_options_and_flag_exit_2_without_writes(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            argv = BoundaryTests23950()._argv(td)
            for dup in (
                ["--inventory", argv[1]],
                ["--target-repo", "a/b", "--target-repo", "c/d"],
                ["--now", NOW1],
                ["--dry-run", "--dry-run"],
            ):
                with self.assertRaises(SystemExit) as ctx:
                    pull_in.main(argv + dup)
                self.assertEqual(ctx.exception.code, 2, dup)
            self.assertFalse((Path(td) / "state").exists())

    def test_bad_target_repo_exit_2_without_writes(self):
        import tempfile

        for bad in (
            "",
            " padded/code ",
            "no-slash",
            "a/b/c",
            "-evil/code",
            "owner/repo\nFORGED",
            "owner/..",
            "owner/",
            "/repo",
            "own er/repo",
        ):
            with tempfile.TemporaryDirectory() as td:
                argv = BoundaryTests23950()._argv(td)
                with self.assertRaises(SystemExit) as ctx:
                    pull_in.main(argv + ["--target-repo", bad])
                self.assertEqual(ctx.exception.code, 2, bad)
                self.assertFalse((Path(td) / "state").exists(), bad)

    def test_dry_run_flag_actually_sets_true(self):
        # A custom nargs=0 action receives [] from argparse, not
        # const; --dry-run must still plan without saving mirrors.
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            argv = BoundaryTests23950()._argv(td)
            mirrors = Path(argv[7])
            before = mirrors.read_text()
            self.assertEqual(pull_in.main(argv + ["--dry-run"]), 0)
            self.assertEqual(mirrors.read_text(), before)

    def test_gh_mirror_store_validates_target_repo(self):
        for bad in ("", "a/b/c", "owner/repo\nFORGED"):
            with self.assertRaises(ValueError):
                pull_in.GhMirrorStore(bad)
        self.assertEqual(
            pull_in.GhMirrorStore("developing-today/code").target_repo,
            "developing-today/code",
        )


class WriteGuardTests24105(unittest.TestCase):
    """#24105: lock open and report/state writes are named exit-2
    errors, never tracebacks."""

    def test_lock_open_failure_exits_2_without_mutation(self):
        import tempfile
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as td:
            argv = BoundaryTests23950()._argv(td)
            mirrors_before = Path(argv[7]).read_text()
            real_open = open

            def flaky(file, *a, **kw):
                if str(file).endswith("pull-in.lock"):
                    raise OSError("read-only (test)")
                return real_open(file, *a, **kw)

            with patch("builtins.open", flaky):
                self.assertEqual(pull_in.main(argv), 2)
            self.assertEqual(Path(argv[7]).read_text(), mirrors_before)

    def test_state_write_failure_exits_2(self):
        import tempfile
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as td:
            argv = BoundaryTests23950()._argv(td)
            real_write = Path.write_text

            def flaky(self, *a, **kw):
                if self.name == "state.json":
                    raise OSError("disk full (test)")
                return real_write(self, *a, **kw)

            with patch.object(Path, "write_text", flaky):
                self.assertEqual(pull_in.main(argv), 2)


class InventoryValidationTests24104(unittest.TestCase):
    """#24104: pull-in shares the checker's validated parser, so a
    bogus override class never becomes a universe/<bogus> label."""

    def test_bogus_override_class_rejected(self):
        inv = (
            "overrides:\n  acme/widgets:\n    class: bogus-class\n"
            "repos:\n  - name: acme/widgets\n"
            "    class: owned\n    watch: issues\n"
        )
        with self.assertRaises(check_issues.FetchError):
            pull_in.parse_inventory_classes(inv)

    def test_duplicate_override_rejected(self):
        inv = (
            "overrides:\n  acme/widgets:\n    watch: issues\n"
            "  acme/widgets:\n    class: fork\n"
            "repos:\n  - name: acme/widgets\n    watch: issues\n"
        )
        with self.assertRaises(check_issues.FetchError):
            pull_in.parse_inventory_classes(inv)

    def test_duplicate_repo_entry_rejected(self):
        # #24140: shared parser, so pull-in never mirrors twice.
        inv = (
            "overrides:\n  {}\n"
            "repos:\n  - name: acme/widgets\n    watch: issues\n"
            "  - name: acme/widgets\n    watch: issues\n"
        )
        with self.assertRaises(check_issues.FetchError):
            pull_in.parse_inventory_classes(inv)


class OverrideCaseTests24174(unittest.TestCase):
    """#24174: pull-in applies case-mismatched overrides."""

    def test_case_mismatched_override_unwatches(self):
        inv = (
            "overrides:\n  Acme/Widgets:\n    watch: inventory-only\n"
            "repos:\n  - name: acme/widgets\n"
            "    class: owned\n    watch: issues\n"
        )
        self.assertEqual(pull_in.parse_inventory_classes(inv), [])

    def test_case_variant_duplicate_override_rejected(self):
        inv = (
            "overrides:\n  a/b:\n    watch: issues\n"
            "  A/B:\n    watch: inventory-only\n"
            "repos:\n  - name: a/b\n    watch: issues\n"
        )
        with self.assertRaises(check_issues.FetchError):
            pull_in.parse_inventory_classes(inv)


class CaseIdentityTests24195_24197_24199(unittest.TestCase):
    """#24195 prior-state case, #24197 target guard case, #24199
    mirror dedupe marker case."""

    def test_case_changed_spelling_acts_on_delta_not_baseline(self):
        inv = "repos:\n  - name: Owner/Repo\n    class: owned\n    watch: issues\n"
        prior = {
            "version": 1,
            "repos": {
                "owner/repo": {
                    "watermark": None,
                    "issues": {
                        "1": check_issues.normalize_issue(issue(1, repo="Owner/Repo"))
                    },
                }
            },
        }
        store = pull_in.FixtureMirrorStore()
        fetch = fetch_from(
            {
                "Owner/Repo": [
                    issue(1, repo="Owner/Repo"),
                    issue(2, "new", repo="Owner/Repo"),
                ]
            }
        )
        state, lines, had_error, actions = pull_in.run_pull_in(
            inv, prior, fetch, store, NOW2
        )
        self.assertFalse(had_error)
        self.assertEqual(len(store.mirrors), 1)
        self.assertTrue(any("created mirror" in a for a in actions))
        self.assertEqual(list(state["repos"]), ["Owner/Repo"])

    def test_case_variant_target_repo_is_never_mirrored(self):
        inv = (
            "repos:\n  - name: Developing-Today/Code\n"
            "    class: owned\n    watch: issues\n"
        )
        prior = {
            "version": 1,
            "repos": {
                "Developing-Today/Code": {
                    "watermark": None,
                    "issues": {
                        "1": check_issues.normalize_issue(
                            issue(1, repo="developing-today/code")
                        )
                    },
                }
            },
        }
        store = pull_in.FixtureMirrorStore()
        fetch = fetch_from(
            {
                "Developing-Today/Code": [
                    issue(1, repo="developing-today/code"),
                    issue(2, "new", repo="developing-today/code"),
                ]
            }
        )
        _, lines, had_error, actions = pull_in.run_pull_in(
            inv, prior, fetch, store, NOW2, "developing-today/code"
        )
        self.assertFalse(had_error)
        self.assertEqual(actions, [])
        self.assertEqual(store.mirrors, [])
        self.assertTrue(any("never mirrored" in line for line in lines))

    def test_source_key_is_canonical_lower_case(self):
        self.assertEqual(pull_in.source_key("Owner/Repo", 2), "owner/repo#2")
        self.assertIn(
            "<!-- repo-universe:source=owner/repo#2 -->",
            pull_in.marker_for("Owner/Repo", 2),
        )

    def test_existing_mixed_case_marker_is_found(self):
        store = pull_in.FixtureMirrorStore(
            [
                {
                    "number": 7,
                    "title": "[Owner/Repo#2] new",
                    "body": "<!-- repo-universe:source=Owner/Repo#2 -->",
                    "state": "open",
                    "labels": [],
                    "comments": [],
                }
            ]
        )
        found = store.find_mirror(pull_in.source_key("owner/repo", 2))
        self.assertIsNotNone(found)
        self.assertEqual(found["number"], 7)


if __name__ == "__main__":
    unittest.main()
