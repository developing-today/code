#!/usr/bin/env python3
"""test_closure_watchdog.py — decision + watermark tests for the
closure watchdog (code#10105).

Oracle: the watchdog reopens an automation close exactly when rule (a)
(open native sub-issues) or rule (b) (closing PR without a closing
keyword) fires, and never when the closing PR carries a closing
keyword, the closer is human, or a human closed inside the guard
window before the bot's echo close. The historical dry-run fixtures
are the #9106 timeline (bot close 2026-11-13T03:04:00Z, PR #9184
title-reference only, 6 open sub-issues — both rules) and the #9078
pattern (closed with 9 open components — rule (a)).

The gh boundary is replaced with an in-memory fake — no network.

Run:  python3 pm-stack/tests/test_closure_watchdog.py
"""

import importlib.util
import json
import sys
import unittest
import urllib.parse
from datetime import datetime, timedelta, timezone
from pathlib import Path

SCRIPT_PATH = Path(__file__).resolve().parent.parent / "closure-watchdog.py"
spec = importlib.util.spec_from_file_location("closure_watchdog", SCRIPT_PATH)
wd = importlib.util.module_from_spec(spec)
spec.loader.exec_module(wd)

BOT = "developing-today[bot]"
HUMAN = "dezren39"


def close_event(actor, at):
    return {"event": "closed", "actor": {"login": actor}, "created_at": at}


def xref_event(number, title, body, merged_at):
    return {
        "event": "cross-referenced",
        "created_at": merged_at,
        "source": {
            "issue": {
                "number": number,
                "title": title,
                "body": body,
                "pull_request": {"merged_at": merged_at},
            }
        },
    }


class FakeGh:
    """In-memory stand-in for GhClient.

    issues: {repo: [issue numbers recently closed]}
    timelines / sub_issues: {(repo, number): ...}
    Records every mutating call in self.calls.
    """

    def __init__(self, issues, timelines, sub_issues):
        self._issues = issues
        self._timelines = timelines
        self._subs = sub_issues
        self.calls = []

    def recently_closed_issues(self, repo, since_iso):
        return [{"number": n} for n in self._issues.get(repo, [])]

    def timeline(self, repo, number):
        return self._timelines.get((repo, number), [])

    def open_sub_issue_count(self, repo, number):
        return self._subs.get((repo, number), 0)

    # failures: {method name: how many more calls of it should raise}
    failures = None

    def _maybe_fail(self, name):
        left = (self.failures or {}).get(name, 0)
        if left:
            self.failures[name] = left - 1
            self.calls.append((name + "_failed",))
            raise RuntimeError(f"{name} failed (test)")

    def reopen(self, repo, number):
        self._maybe_fail("reopen")
        self.calls.append(("reopen", repo, number))

    def remove_label(self, repo, number, label):
        self._maybe_fail("remove_label")
        self.calls.append(("remove_label", repo, number, label))

    def comment(self, repo, number, body):
        self._maybe_fail("comment")
        self.calls.append(("comment", repo, number, body))


REPO = "developing-today/code"


class DecideCloseTests(unittest.TestCase):
    def test_closing_keyword_variants(self):
        for text in ("Closes #5", "fixes #5", "Resolved #5", "close #5"):
            self.assertTrue(wd.has_closing_keyword(text, 5), text)
        for text in ("Refs #5", "see #5", "Closes #6", "", None):
            self.assertFalse(wd.has_closing_keyword(text, 5), text)

    def test_legit_closes_keyword_close_untouched(self):
        rules, _ = wd.decide_close(
            actor=BOT,
            human_close_before=False,
            open_sub_issues=0,
            closing_pr={
                "number": 9,
                "title": "x",
                "body": "Closes #5",
                "merged_at": "2026-11-13T03:03:53Z",
            },
            issue_number=5,
        )
        self.assertEqual(rules, [])

    def test_human_close_untouched(self):
        rules, _ = wd.decide_close(
            actor=HUMAN,
            human_close_before=False,
            open_sub_issues=3,
            closing_pr=None,
            issue_number=5,
        )
        self.assertEqual(rules, [])

    def test_bot_close_no_pr_no_open_subs_untouched(self):
        rules, _ = wd.decide_close(
            actor=BOT,
            human_close_before=False,
            open_sub_issues=0,
            closing_pr=None,
            issue_number=5,
        )
        self.assertEqual(rules, [])


class ProcessRepoTests(unittest.TestCase):
    def test_9106_fixture_both_rules_fire(self):
        # PR #9184 merged 2026-11-13T03:03:53Z, title reference only;
        # bot closed #9106 at 03:04:00Z with 6 open sub-issues.
        gh = FakeGh(
            issues={REPO: [9106]},
            timelines={
                (REPO, 9106): [
                    xref_event(
                        9184,
                        "design note (#9106)",
                        "Refs #9106",
                        "2026-11-13T03:03:53Z",
                    ),
                    close_event(BOT, "2026-11-13T03:04:00Z"),
                ]
            },
            sub_issues={(REPO, 9106): 6},
        )
        actions, watermark = wd.process_repo(gh, REPO, None)
        self.assertEqual(len(actions), 1)
        self.assertEqual(
            sorted(actions[0]["rules"]), ["open-sub-issues", "refs-only-merge"]
        )
        self.assertEqual(actions[0]["closing_pr"], 9184)
        kinds = [c[0] for c in gh.calls]
        self.assertEqual(kinds, ["reopen", "remove_label", "comment"])
        self.assertIn("#9184", gh.calls[2][3])
        self.assertEqual(watermark, "2026-11-13T03:04:00Z")

    def test_9078_fixture_open_sub_issues_rule_fires(self):
        gh = FakeGh(
            issues={REPO: [9078]},
            timelines={
                (REPO, 9078): [
                    xref_event(9088, "slice", "Refs #9078", "2026-11-12T23:07:10Z"),
                    close_event(BOT, "2026-11-12T23:07:19Z"),
                ]
            },
            sub_issues={(REPO, 9078): 9},
        )
        actions, _ = wd.process_repo(gh, REPO, None)
        self.assertEqual(len(actions), 1)
        self.assertIn("open-sub-issues", actions[0]["rules"])

    def test_legit_closes_keyword_close_not_reopened(self):
        gh = FakeGh(
            issues={REPO: [10107]},
            timelines={
                (REPO, 10107): [
                    xref_event(
                        10190, "fixture", "Closes #10107", "2026-11-14T17:04:11Z"
                    ),
                    close_event(BOT, "2026-11-14T17:04:17Z"),
                ]
            },
            sub_issues={(REPO, 10107): 0},
        )
        actions, _ = wd.process_repo(gh, REPO, None)
        self.assertEqual(actions, [])
        self.assertEqual(gh.calls, [])

    def test_human_close_inside_guard_window_not_reopened(self):
        gh = FakeGh(
            issues={REPO: [42]},
            timelines={
                (REPO, 42): [
                    close_event(HUMAN, "2026-11-14T10:00:00Z"),
                    close_event(BOT, "2026-11-14T10:01:00Z"),
                ]
            },
            sub_issues={(REPO, 42): 2},
        )
        actions, _ = wd.process_repo(gh, REPO, None)
        self.assertEqual(actions, [])
        self.assertEqual(gh.calls, [])

    def test_watermark_processes_each_close_once(self):
        gh = FakeGh(
            issues={REPO: [9106]},
            timelines={
                (REPO, 9106): [
                    xref_event(
                        9184,
                        "design note (#9106)",
                        "Refs #9106",
                        "2026-11-13T03:03:53Z",
                    ),
                    close_event(BOT, "2026-11-13T03:04:00Z"),
                ]
            },
            sub_issues={(REPO, 9106): 6},
        )
        _, watermark = wd.process_repo(gh, REPO, None)
        calls_after_first = list(gh.calls)
        actions2, watermark2 = wd.process_repo(gh, REPO, watermark)
        self.assertEqual(actions2, [])
        self.assertEqual(gh.calls, calls_after_first)
        self.assertEqual(watermark2, watermark)

    def test_dry_run_reports_without_acting(self):
        gh = FakeGh(
            issues={REPO: [9106]},
            timelines={
                (REPO, 9106): [
                    close_event(BOT, "2026-11-13T03:04:00Z"),
                ]
            },
            sub_issues={(REPO, 9106): 1},
        )
        actions, _ = wd.process_repo(gh, REPO, None, dry_run=True)
        self.assertEqual(len(actions), 1)
        self.assertTrue(actions[0]["dry_run"])
        self.assertEqual(gh.calls, [])


class CountingFakeGh(FakeGh):
    def __init__(self, *a, **kw):
        super().__init__(*a, **kw)
        self.sub_calls = []

    def open_sub_issue_count(self, repo, number):
        self.sub_calls.append((repo, number))
        return super().open_sub_issue_count(repo, number)


class CheapestFirstTests(unittest.TestCase):
    """#18151: the per-issue sub_issues gh call is skipped when the
    close cannot fire anyway (non-policed actor, or a human close
    inside the guard window) — decide_close returns no rules for
    those closes regardless of the open sub-issue count."""

    def test_human_close_skips_sub_issues_call(self):
        gh = CountingFakeGh(
            issues={REPO: [42]},
            timelines={(REPO, 42): [close_event(HUMAN, "2026-11-14T10:00:00Z")]},
            sub_issues={(REPO, 42): 5},
        )
        actions, _ = wd.process_repo(gh, REPO, None)
        self.assertEqual(actions, [])
        self.assertEqual(gh.sub_calls, [])

    def test_bot_echo_after_human_close_skips_sub_issues_call(self):
        gh = CountingFakeGh(
            issues={REPO: [42]},
            timelines={
                (REPO, 42): [
                    close_event(HUMAN, "2026-11-14T10:00:00Z"),
                    close_event(BOT, "2026-11-14T10:01:00Z"),
                ]
            },
            sub_issues={(REPO, 42): 5},
        )
        actions, _ = wd.process_repo(gh, REPO, None)
        self.assertEqual(actions, [])
        self.assertEqual(gh.sub_calls, [])

    def test_policed_bot_close_still_fetches_sub_issues(self):
        gh = CountingFakeGh(
            issues={REPO: [9106]},
            timelines={(REPO, 9106): [close_event(BOT, "2026-11-13T03:04:00Z")]},
            sub_issues={(REPO, 9106): 6},
        )
        actions, _ = wd.process_repo(gh, REPO, None)
        self.assertEqual(len(actions), 1)
        self.assertEqual(gh.sub_calls, [(REPO, 9106)])


class GhTimeoutTests(unittest.TestCase):
    """#18151: a wedged gh call must surface as a named timeout error,
    never hang the run silently."""

    def test_run_timeout_raises_named_error(self):
        import subprocess as sp

        real_run = sp.run

        def hanging_run(*a, **kw):
            raise sp.TimeoutExpired(cmd="gh", timeout=kw.get("timeout", 0))

        sp.run = hanging_run
        try:
            with self.assertRaises(RuntimeError) as ctx:
                wd.GhClient().run(["api", "repos/x/y"])
        finally:
            sp.run = real_run
        self.assertIn("timed out", str(ctx.exception))


class PerRepoStateSaveTests(unittest.TestCase):
    """#18151: state is saved as each repo finishes, so a run that
    dies on a later repo keeps the earlier repos' progress."""

    def test_state_saved_before_later_repo_failure(self):
        import tempfile

        real_process_repo = wd.process_repo

        def fake_process_repo(client, repo, watermark_iso, dry_run=False, **_kw):
            if repo == "developing-today-forks/opencode":
                raise RuntimeError("boom")
            return [], "2026-12-01T00:00:00Z"

        wd.process_repo = fake_process_repo
        try:
            with tempfile.TemporaryDirectory() as td:
                state_path = str(Path(td) / "state.json")
                with self.assertRaises(RuntimeError):
                    wd.main(["--state", state_path])
                saved = wd.load_state(state_path)
        finally:
            wd.process_repo = real_process_repo
        self.assertEqual(saved.get("developing-today/code"), "2026-12-01T00:00:00Z")
        self.assertNotIn("developing-today-forks/opencode", saved)


class StateSaveAtomicityTests(unittest.TestCase):
    """#19279: save_state must be atomic — a kill between truncate
    and flush of the old write_text() left state.json empty or
    half-written and load_state then raised, losing the crash-resume
    property #18151 added the per-repo saves for.

    Oracle: after every save_state call the target holds exactly the
    saved JSON, no .tmp sibling remains, and a stale .tmp left by a
    crashed earlier save neither corrupts load_state nor survives
    the next save.
    """

    def test_save_writes_exact_json_and_leaves_no_tmp(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            state_path = str(Path(td) / "state.json")
            wd.save_state(state_path, {"developing-today/code": "2026-12-01T00:00:00Z"})
            self.assertEqual(
                wd.load_state(state_path),
                {"developing-today/code": "2026-12-01T00:00:00Z"},
            )
            self.assertFalse(Path(state_path + ".tmp").exists())

    def test_stale_tmp_is_ignored_by_load_and_cleared_by_save(self):
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            state_path = Path(td) / "state.json"
            wd.save_state(str(state_path), {"a": 1})
            # Simulate a crashed later save: torn temp file on disk.
            Path(str(state_path) + ".tmp").write_text('{"a": 2, "b": ')
            self.assertEqual(wd.load_state(str(state_path)), {"a": 1})
            wd.save_state(str(state_path), {"a": 2})
            self.assertEqual(wd.load_state(str(state_path)), {"a": 2})
            self.assertFalse(Path(str(state_path) + ".tmp").exists())


class FlakyGh(FakeGh):
    """FakeGh whose timeline read fails for the given issue numbers
    (always, or only on the first attempt when fail_once is set)."""

    def __init__(self, *a, fail_always=(), fail_once=(), closed_ats=None, **kw):
        super().__init__(*a, **kw)
        self._fail_always = set(fail_always)
        self._fail_once = set(fail_once)
        self._closed_ats = closed_ats or {}
        self.timeline_calls = []

    def recently_closed_issues(self, repo, since_iso):
        return [
            {"number": n, "closed_at": self._closed_ats.get(n)}
            for n in self._issues.get(repo, [])
        ]

    def timeline(self, repo, number):
        self.timeline_calls.append(number)
        if number in self._fail_always:
            raise RuntimeError("gh api repos/x timeline timed out after 30s")
        if number in self._fail_once:
            self._fail_once.discard(number)
            raise RuntimeError("gh api repos/x timeline timed out after 30s")
        return super().timeline(repo, number)


class PerIssueFailureTests(unittest.TestCase):
    """#18190 defect 1: one issue's timed-out gh call must not kill
    the run — retry once, then log + skip that issue, keep going,
    and never advance the watermark past the skipped close."""

    def test_timeline_timeout_is_retried_once(self):
        gh = FlakyGh(
            issues={REPO: [9106]},
            timelines={(REPO, 9106): [close_event(BOT, "2026-11-13T03:04:00Z")]},
            sub_issues={(REPO, 9106): 6},
            fail_once={9106},
        )
        actions, watermark = wd.process_repo(gh, REPO, None)
        self.assertEqual(len(actions), 1)
        self.assertEqual(gh.timeline_calls, [9106, 9106])
        self.assertEqual(watermark, "2026-11-13T03:04:00Z")

    def test_persistent_timeout_skips_issue_and_caps_watermark(self):
        gh = FlakyGh(
            issues={REPO: [9106, 9200]},
            timelines={
                (REPO, 9106): [close_event(BOT, "2026-11-13T03:04:00Z")],
                (REPO, 9200): [close_event(BOT, "2026-11-13T04:04:00Z")],
            },
            sub_issues={(REPO, 9106): 6, (REPO, 9200): 2},
            fail_always={9106},
            closed_ats={9106: "2026-11-13T03:04:00Z", 9200: "2026-11-13T04:04:00Z"},
        )
        actions, watermark = wd.process_repo(gh, REPO, None)
        # The later, readable issue is still processed and reopened.
        self.assertEqual([a["issue"] for a in actions], [9200])
        # The skipped close was never examined, so the watermark must
        # not advance past it (it stays at the incoming watermark).
        self.assertIsNone(watermark)


class RecentlyClosedPaginationTests(unittest.TestCase):
    """#18190 defect 2: the recently-closed list must be read through
    every page — page 1 alone is all stale-updated old closes on a
    busy repo, which pinned the code watermark at 2026-11-25.
    #23224: the traversal must be cursor-based — the #18190 offset
    pagination (?page=N) 422s at page=100 on the code repo's backlog
    window, so no `page` parameter may be sent at all."""

    def test_paginated_fetch_returns_all_items_without_page_param(self):
        # The list is now walked page by page through api_page
        # (gh api -i, Link header) instead of one --paginate call,
        # so simulate two pages that way: page 1 carries a Link
        # rel="next" URL, page 2 carries none. The window is one
        # hour, so there is exactly one chunk.
        now = datetime.now(timezone.utc)
        since = now - timedelta(hours=1)
        updated = (since + timedelta(minutes=30)).isoformat().replace(
            "+00:00", "Z"
        )
        captured = {}

        class Stdout:
            def __init__(self, stdout):
                self.stdout = stdout

        class PagingGh(wd.GhClient):
            def run(self, args, check=True):
                captured.setdefault("args", []).append(args)
                if len(captured["args"]) == 1:
                    body = json.dumps(
                        [{"number": i, "updated_at": updated} for i in range(100)]
                    )
                    out = (
                        "HTTP/2.0 200 OK\n"
                        'Link: <https://api.github.com/next-page>; rel="next"\n'
                        "\n" + body
                    )
                else:
                    body = json.dumps(
                        [
                            {"number": i, "updated_at": updated}
                            for i in range(100, 102)
                        ]
                    )
                    out = "HTTP/2.0 200 OK\n\n" + body
                return Stdout(out)

        issues = PagingGh().recently_closed_issues(
            "developing-today/code", since.isoformat()
        )
        # Two requests: the constructed first page and the verbatim
        # Link follow-up.
        self.assertEqual(len(captured["args"]), 2)
        first = captured["args"][0]
        self.assertEqual(first[:2], ["api", "-i"])
        params = urllib.parse.parse_qs(first[-1].split("?", 1)[1])
        self.assertNotIn("page", params)
        self.assertEqual(params["since"], [since.isoformat()])
        self.assertNotIn("+", first[-1].split("?", 1)[1])
        # The follow-up follows GitHub's Link URL verbatim — a
        # cursor URL served by GitHub, not a `page` parameter we
        # constructed (#23224).
        self.assertEqual(
            captured["args"][1][-1], "https://api.github.com/next-page"
        )
        self.assertEqual([i["number"] for i in issues], list(range(102)))


class OpenSubIssueCountPaginationTests(unittest.TestCase):
    """#23249: the sub-issues read must be cursor-based like the
    recently-closed list (#23224) and the timeline (#23235) — a
    single `per_page=100` page misses open sub-issues past the
    first 100, so the open-sub-issues rule under-fires.

    Oracle: an open sub-issue past the first 100 is counted, and
    no `page` parameter is sent."""

    def test_open_sub_issue_past_first_page_is_counted(self):
        captured = {}

        class Stdout:
            def __init__(self, stdout):
                self.stdout = stdout

        class PagingGh(wd.GhClient):
            def run(self, args, check=True):
                captured["args"] = args
                # Simulate gh --paginate concatenating two pages:
                # 100 closed sub-issues, then one open one.
                payload = [{"state": "closed"} for _ in range(100)]
                payload.append({"state": "open"})
                return Stdout(json.dumps(payload))

        count = PagingGh().open_sub_issue_count(REPO, 9106)
        self.assertIn("--paginate", captured["args"])
        path = captured["args"][-1]
        params = urllib.parse.parse_qs(path.split("?", 1)[1])
        self.assertNotIn("page", params)
        self.assertEqual(count, 1)


class RecentlyClosedIssuesUrlTests(unittest.TestCase):
    def test_since_query_is_percent_encoded(self):
        """Regression (2026-11-25, #10105): the since timestamp's
        "+00:00" offset must reach GitHub percent-encoded. A raw "+"
        in the query string decodes as a space, the issues list comes
        back empty, and the watchdog silently processes nothing --
        the fake-boundary tests cannot see this, so capture the real
        GhClient path here."""
        # The window is one hour, so there is exactly one chunk.
        now = datetime.now(timezone.utc)
        since = now - timedelta(hours=1)
        captured = {}

        class CapturingGh(wd.GhClient):
            def api_page(self, path):
                captured["path"] = path
                return [], None

        CapturingGh().recently_closed_issues(
            "developing-today/code", since.isoformat()
        )
        query = captured["path"].split("?", 1)[1]
        params = urllib.parse.parse_qs(query)
        self.assertEqual(params["since"], [since.isoformat()])
        self.assertNotIn("+", query)
        # #23224: no offset-pagination `page` parameter may be sent.
        self.assertNotIn("page", params)


class RecentlyClosedChunkingTests(unittest.TestCase):
    """Chunked recently-closed list (this fix): the window is split
    into 1-day chunks and each chunk is walked page by page, so no
    single gh call fetches a multi-thousand-issue result set inside
    one 30s budget — the code repo's 16-day window (~2,800 closes)
    timed the old single call out twice on 2026-12-12.

    Oracle: chunks merge in order with boundary duplicates removed
    and PRs filtered; a page that fails once is retried; a page
    that keeps failing raises so process_repo skips the repo with
    its watermark untouched; page fetches stop at the chunk end;
    a runaway page walk fails loudly at the cap."""

    def _chunking_gh(self, chunks, fail=None):
        class ChunkingGh(wd.GhClient):
            """GhClient whose page layer is canned.

            chunks maps a chunk's `since` value to its pages; each
            page is a list of issue dicts. Follow-ups arrive as
            "next:<since>:<idx>". fail maps (since, page index) to
            how many more api_page calls for that page should raise
            RuntimeError (a wedged gh call).
            """

            def __init__(self, chunks, fail=None):
                self._chunks = chunks
                self._fail = dict(fail or {})
                self.paths = []

            def api_page(self, path):
                self.paths.append(path)
                if path.startswith("next:"):
                    rest = path[len("next:"):]
                    since, idx = rest.rsplit(":", 1)
                    idx = int(idx)
                else:
                    since = urllib.parse.parse_qs(path.split("?", 1)[1])[
                        "since"
                    ][0]
                    idx = 0
                key = (since, idx)
                if self._fail.get(key, 0):
                    self._fail[key] -= 1
                    raise RuntimeError(
                        "gh api repos/x/issues timed out after 30s"
                    )
                pages = self._chunks[since]
                items = pages[idx]
                nxt = (
                    f"next:{since}:{idx + 1}"
                    if idx + 1 < len(pages)
                    else None
                )
                return items, nxt

        return ChunkingGh(chunks, fail)

    def _window(self, days=3, hours=1):
        """(since_dt, [chunk starts]) for a window ending now."""
        now = datetime.now(timezone.utc)
        since_dt = now - timedelta(days=days, hours=hours)
        starts = []
        t = since_dt
        while t < now:
            starts.append(t)
            t += timedelta(days=1)
        return since_dt, starts

    def _issue(self, number, at):
        return {"number": number, "updated_at": at}

    def test_chunks_merge_across_days(self):
        since_dt, starts = self._window()
        chunks = {}
        expected = []
        for k, start in enumerate(starts):
            at = (start + timedelta(minutes=30)).isoformat().replace(
                "+00:00", "Z"
            )
            page = [
                self._issue(100 + k * 10 + 1, at),
                self._issue(100 + k * 10 + 2, at),
            ]
            if k == 1:
                # A boundary-exact close is offered by both adjacent
                # chunks; it must be examined once.
                boundary = starts[1].isoformat().replace("+00:00", "Z")
                page.append(self._issue(999, boundary))
            if k == 2:
                # Pull requests ride the issues list; they are not
                # issues and must be filtered.
                page.append(
                    {
                        "number": 555,
                        "updated_at": at,
                        "pull_request": {"url": "x"},
                    }
                )
            chunks[start.isoformat()] = [page]
            expected.extend([100 + k * 10 + 1, 100 + k * 10 + 2])
        # The boundary issue also rides the first chunk's page.
        chunks[starts[0].isoformat()][0].append(
            self._issue(999, starts[1].isoformat().replace("+00:00", "Z"))
        )
        expected.append(999)

        gh = self._chunking_gh(chunks)
        issues = gh.recently_closed_issues(REPO, since_dt.isoformat())
        self.assertEqual(
            sorted(i["number"] for i in issues), sorted(expected)
        )
        self.assertEqual(
            [i["number"] for i in issues].count(999), 1, "boundary dup"
        )
        self.assertNotIn(555, [i["number"] for i in issues])
        # One initial request per chunk, stepping exactly one day,
        # each with a percent-encoded since and no `page` param.
        initial = [p for p in gh.paths if not p.startswith("next:")]
        self.assertEqual(len(initial), len(starts))
        sinces = [
            urllib.parse.parse_qs(p.split("?", 1)[1])["since"][0]
            for p in initial
        ]
        self.assertEqual(sinces, [s.isoformat() for s in starts])
        for p in initial:
            params = urllib.parse.parse_qs(p.split("?", 1)[1])
            self.assertNotIn("page", params)
            self.assertNotIn("+", p.split("?", 1)[1])

    def test_page_timeout_is_retried_once(self):
        now = datetime.now(timezone.utc)
        since_dt = now - timedelta(hours=1)
        at = (since_dt + timedelta(minutes=30)).isoformat().replace(
            "+00:00", "Z"
        )
        gh = self._chunking_gh(
            {since_dt.isoformat(): [[self._issue(9106, at)]]},
            fail={(since_dt.isoformat(), 0): 1},
        )
        issues = gh.recently_closed_issues(REPO, since_dt.isoformat())
        self.assertEqual([i["number"] for i in issues], [9106])
        # The same page was requested twice: attempt + retry.
        self.assertEqual(len(gh.paths), 2)
        self.assertEqual(gh.paths[0], gh.paths[1])

    def test_persistent_page_failure_skips_repo(self):
        now = datetime.now(timezone.utc)
        since_dt = now - timedelta(hours=1)
        gh = self._chunking_gh(
            {}, fail={(since_dt.isoformat(), 0): 2}
        )
        with self.assertRaises(RuntimeError):
            gh.recently_closed_issues(REPO, since_dt.isoformat())
        # ...and process_repo turns that into a skip with the
        # watermark untouched (the #18190 skip guard), not a crash.
        # process_repo scans from watermark - 1h, so the failing
        # chunk starts an hour before the watermark.
        watermark = (now - timedelta(hours=1)).isoformat()
        chunk_since = (now - timedelta(hours=2)).isoformat()
        gh2 = self._chunking_gh({}, fail={(chunk_since, 0): 2})
        actions, new_watermark = wd.process_repo(gh2, REPO, watermark)
        self.assertEqual(actions, [])
        self.assertEqual(new_watermark, watermark)

    def test_fetch_stops_at_chunk_end(self):
        now = datetime.now(timezone.utc)
        since_dt = now - timedelta(hours=1)
        inside = (since_dt + timedelta(minutes=30)).isoformat().replace(
            "+00:00", "Z"
        )
        past = (now + timedelta(hours=1)).isoformat().replace(
            "+00:00", "Z"
        )
        gh = self._chunking_gh(
            {
                since_dt.isoformat(): [
                    [self._issue(1, inside), self._issue(2, inside)],
                    [self._issue(3, past)],
                    [self._issue(4, past)],
                ]
            }
        )
        issues = gh.recently_closed_issues(REPO, since_dt.isoformat())
        self.assertEqual([i["number"] for i in issues], [1, 2])
        # Two page fetches: the initial page and the one that
        # proved the chunk was over. The third page was never asked
        # for.
        self.assertEqual(len(gh.paths), 2)

    def test_page_cap_fails_loudly(self):
        now = datetime.now(timezone.utc)
        since_dt = now - timedelta(hours=1)
        at = (since_dt + timedelta(minutes=30)).isoformat().replace(
            "+00:00", "Z"
        )
        pages = [[self._issue(i, at)] for i in range(wd.LIST_MAX_PAGES_PER_CHUNK + 1)]
        gh = self._chunking_gh({since_dt.isoformat(): pages})
        with self.assertRaises(RuntimeError):
            gh.recently_closed_issues(REPO, since_dt.isoformat())


class RecentlyClosedAdaptiveChunkingTests(unittest.TestCase):
    """Adaptive subdivision (this fix): a chunk whose page walk
    hits the cap splits in half and walks each half instead of
    failing. The 2026-12-12 sweep checkpointed the code watermark
    to 19:07Z; the shifted grid put >5,000 updated closes inside
    the next 1-day chunk, the chunk exceeded 50 pages, and every
    rerun rebuilt the identical grid and skipped the repo at the
    identical chunk — the watermark could never advance.

    Oracle: an oversized chunk returns the full merged set with
    the boundary close deduped; subdivision recurses until every
    window fits and terminates (bounded page calls); a window at
    the minimum width that still overflows raises, so
    process_repo skips the repo with its watermark untouched."""

    def _gh(self, chunks):
        class AdaptiveGh(wd.GhClient):
            """GhClient whose page layer is canned, in the shape
            of RecentlyClosedChunkingTests' fake: chunks maps a
            window's `since` value to its pages; follow-ups arrive
            as "next:<since>:<idx>". Windows created by
            subdivision are keyed by their own `since`, except a
            first half, which shares its parent's `since` and so
            re-walks the same stream, stopping at its own end."""

            def __init__(self, chunks):
                self._chunks = chunks
                self.paths = []

            def api_page(self, path):
                self.paths.append(path)
                if path.startswith("next:"):
                    rest = path[len("next:"):]
                    since, idx = rest.rsplit(":", 1)
                    idx = int(idx)
                else:
                    since = urllib.parse.parse_qs(path.split("?", 1)[1])[
                        "since"
                    ][0]
                    idx = 0
                pages = self._chunks[since]
                items = pages[idx]
                nxt = (
                    f"next:{since}:{idx + 1}"
                    if idx + 1 < len(pages)
                    else None
                )
                return items, nxt

        return AdaptiveGh(chunks)

    def _issue(self, number, at):
        return {"number": number, "updated_at": at}

    def _initial_sinces(self, gh):
        return [
            urllib.parse.parse_qs(p.split("?", 1)[1])["since"][0]
            for p in gh.paths
            if not p.startswith("next:")
        ]

    def test_oversized_chunk_subdivides_and_merges(self):
        now = datetime.now(timezone.utc)
        start = now - timedelta(hours=25)
        mid = start + timedelta(hours=12)
        day2 = start + timedelta(hours=24)
        first = (start + timedelta(hours=1)).isoformat()
        second = (start + timedelta(hours=13)).isoformat()
        # One stream for the day chunk (and its first half, which
        # shares the chunk's `since`): 60 one-item pages. The full
        # walk hits the 50-page cap; the first-half walk stops at
        # the first item past mid.
        stream = [[self._issue(n, first)] for n in range(1, 31)]
        stream.append([self._issue(999, mid.isoformat())])
        stream += [[self._issue(n, second)] for n in range(31, 60)]
        chunks = {
            start.isoformat(): stream,
            mid.isoformat(): [[self._issue(999, mid.isoformat())]]
            + [[self._issue(n, second)] for n in range(31, 60)],
            day2.isoformat(): [
                [self._issue(777, day2.isoformat())]
            ],
        }
        gh = self._gh(chunks)
        issues = gh.recently_closed_issues(REPO, start.isoformat())
        numbers = [i["number"] for i in issues]
        self.assertEqual(
            sorted(numbers), sorted(list(range(1, 60)) + [999, 777])
        )
        # The boundary-exact close at mid is offered by both
        # halves; it is returned once.
        self.assertEqual(numbers.count(999), 1, "boundary dup")
        # The second half was walked as its own window.
        self.assertIn(mid.isoformat(), self._initial_sinces(gh))

    def test_subdivision_recurses_and_terminates(self):
        now = datetime.now(timezone.utc)
        start = now - timedelta(hours=25)
        half = start + timedelta(hours=12)
        quarter = start + timedelta(hours=6)
        day2 = start + timedelta(hours=24)
        # Q1 + Q2 = 60 pages under the first half's `since`: the
        # day walk and the half walk both overflow, so subdivision
        # must recurse to quarters before any window fits.
        stream = [
            [self._issue(n, (start + timedelta(hours=1)).isoformat())]
            for n in range(101, 131)
        ] + [
            [self._issue(n, (start + timedelta(hours=7)).isoformat())]
            for n in range(131, 161)
        ]
        chunks = {
            start.isoformat(): stream,
            quarter.isoformat(): [
                [self._issue(n, (start + timedelta(hours=7)).isoformat())]
                for n in range(131, 161)
            ]
            + [
                [
                    self._issue(
                        555, (start + timedelta(hours=13)).isoformat()
                    )
                ]
            ],
            half.isoformat(): [
                [self._issue(n, (start + timedelta(hours=13)).isoformat())]
                for n in range(161, 181)
            ]
            + [
                [self._issue(n, (start + timedelta(hours=19)).isoformat())]
                for n in range(181, 201)
            ],
            day2.isoformat(): [[self._issue(888, day2.isoformat())]],
        }
        gh = self._gh(chunks)
        issues = gh.recently_closed_issues(REPO, start.isoformat())
        self.assertEqual(
            sorted(i["number"] for i in issues),
            sorted(list(range(101, 201)) + [888]),
        )
        # Both subdivision levels were walked as their own
        # windows, and the total page-call count stayed bounded:
        # subdivision terminated instead of splitting forever.
        sinces = self._initial_sinces(gh)
        self.assertIn(quarter.isoformat(), sinces)
        self.assertIn(half.isoformat(), sinces)
        self.assertLess(len(gh.paths), 250)

    def test_minimum_window_overflow_still_skips_repo(self):
        class AlwaysNextGh(wd.GhClient):
            """A wedged Link cycle: every page claims a next page,
            so every window overflows the cap no matter how far it
            subdivides. Items sit one minute after the window's
            `since`, so no walk ever stops early at a window end."""

            def __init__(self):
                self.paths = []

            def api_page(self, path):
                self.paths.append(path)
                if path.startswith("next:"):
                    since, idx = path[len("next:"):].rsplit(":", 1)
                    idx = int(idx)
                else:
                    since = urllib.parse.parse_qs(path.split("?", 1)[1])[
                        "since"
                    ][0]
                    idx = 0
                at = (
                    wd.parse_iso(since) + timedelta(minutes=1)
                ).isoformat()
                return (
                    [{"number": 1, "updated_at": at}],
                    f"next:{since}:{idx + 1}",
                )

        now = datetime.now(timezone.utc)
        # A single 30-minute window is already at the minimum
        # width: overflow raises instead of subdividing.
        since_dt = now - timedelta(minutes=30)
        gh = AlwaysNextGh()
        with self.assertRaises(RuntimeError) as ctx:
            gh.recently_closed_issues(REPO, since_dt.isoformat())
        self.assertIn("exceeded", str(ctx.exception))
        # ...and through process_repo the repo skips cleanly with
        # its watermark untouched (the #18190 skip guard), even
        # though the 2-hour scan window subdivides once first.
        watermark = (now - timedelta(hours=1)).isoformat()
        actions, new_watermark = wd.process_repo(
            AlwaysNextGh(), REPO, watermark
        )
        self.assertEqual(actions, [])
        self.assertEqual(new_watermark, watermark)


class PartialRepairTests(unittest.TestCase):
    """#21327: the repair is reopen, then remove status:done, then the
    evidence comment. A reopened issue leaves the closed-issue scan,
    so a later step that fails must be kept and retried on the next
    run, not lost.

    Oracle: when reopen succeeds and remove_label fails (twice, past
    the one immediate retry), the run records a pending repair owing
    remove_label and comment; the next run, with gh healthy, removes
    the label and posts the comment, and clears the pending entry. A
    failed reopen is not pending: the close is re-examined instead.
    """

    def _bot_close(self, failures=None):
        gh = FakeGh(
            issues={REPO: [9106]},
            timelines={
                (REPO, 9106): [
                    xref_event(
                        9184, "note (#9106)", "Refs #9106", "2026-11-13T03:03:53Z"
                    ),
                    close_event(BOT, "2026-11-13T03:04:00Z"),
                ]
            },
            sub_issues={},
        )
        gh.failures = dict(failures or {})
        return gh

    def test_reopen_ok_remove_label_fails_then_next_run_heals(self):
        import tempfile

        gh = self._bot_close({"remove_label": 2})
        real_client = wd.GhClient
        wd.GhClient = lambda: gh
        try:
            with tempfile.TemporaryDirectory() as td:
                state_path = str(Path(td) / "state.json")
                self.assertEqual(wd.main(["--state", state_path, "--repo", REPO]), 0)
                saved = wd.load_state(state_path)
                pending = saved[wd.PENDING_KEY]
                self.assertEqual(len(pending), 1)
                self.assertEqual(pending[0]["issue"], 9106)
                self.assertEqual(pending[0]["steps"], ["remove_label", "comment"])
                self.assertIn("#9184", pending[0]["body"])
                self.assertNotIn("comment", [c[0] for c in gh.calls])

                # Next run: gh is healthy, and the issue is no longer in
                # the closed scan (it was reopened).
                gh._issues = {}
                gh.calls = []
                self.assertEqual(wd.main(["--state", state_path, "--repo", REPO]), 0)
                kinds = [c[0] for c in gh.calls]
                self.assertEqual(kinds, ["remove_label", "comment"])
                self.assertIn("#9184", gh.calls[1][3])
                self.assertNotIn(wd.PENDING_KEY, wd.load_state(state_path))
        finally:
            wd.GhClient = real_client

    def test_single_transient_failure_is_retried_in_place(self):
        gh = self._bot_close({"comment": 1})
        actions, _ = wd.process_repo(gh, REPO, None)
        self.assertEqual(len(actions), 1)
        self.assertNotIn("pending_repair", actions[0])
        self.assertEqual(
            [c[0] for c in gh.calls],
            ["reopen", "remove_label", "comment_failed", "comment"],
        )

    def test_comment_failure_keeps_only_the_comment_owed(self):
        gh = self._bot_close({"comment": 2})
        actions, _ = wd.process_repo(gh, REPO, None)
        self.assertEqual(actions[0]["pending_repair"]["steps"], ["comment"])

    def test_failed_reopen_is_reexamined_not_pending(self):
        gh = self._bot_close({"reopen": 2})
        actions, watermark = wd.process_repo(gh, REPO, None)
        self.assertEqual(actions, [])
        self.assertIsNone(watermark)
        self.assertNotIn("remove_label", [c[0] for c in gh.calls])

    def test_still_failing_pending_repair_stays_owed(self):
        gh = self._bot_close({"remove_label": 2})
        pending = [
            {
                "repo": REPO,
                "issue": 7,
                "body": "b",
                "steps": ["remove_label", "comment"],
            }
        ]
        left = wd.retry_pending_repairs(gh, pending)
        self.assertEqual(left, pending)


class RemoveLabelTests(unittest.TestCase):
    """#21327: remove_label used check=False and swallowed every
    failure. A 404 (label already gone) is still fine; anything else
    must raise so the repair is retried."""

    class _Out:
        def __init__(self, rc, stderr):
            self.returncode = rc
            self.stderr = stderr
            self.stdout = ""

    def _client(self, rc, stderr):
        c = wd.GhClient()
        c.run = lambda args, check=True: self._Out(rc, stderr)
        return c

    def test_404_is_tolerated(self):
        self._client(1, "gh: Label does not exist (HTTP 404)").remove_label(
            REPO, 1, wd.DONE_LABEL
        )

    def test_other_failure_raises(self):
        with self.assertRaises(RuntimeError):
            self._client(1, "gh: Server Error (HTTP 502)").remove_label(
                REPO, 1, wd.DONE_LABEL
            )


class ListFailingGh(FakeGh):
    """FakeGh whose recently-closed list call raises for the given
    repos, as a wedged gh call does after its 30s timeout."""

    def __init__(self, *a, list_fail_repos=(), **kw):
        super().__init__(*a, **kw)
        self._list_fail_repos = set(list_fail_repos)

    def recently_closed_issues(self, repo, since_iso):
        if repo in self._list_fail_repos:
            raise RuntimeError(
                "gh api repos/x/issues timed out after 30s (wedged gh call)"
            )
        return super().recently_closed_issues(repo, since_iso)


class ListCallFailureTests(unittest.TestCase):
    """#18190 defect 1, repo level: the recently-closed list call is
    a gh call too. When it wedges, the run must not die — the repo
    is skipped with its watermark untouched (nothing was examined),
    the remaining repos are still swept, and the run still reaches
    its summary.

    Oracle: process_repo returns no actions and the incoming
    watermark for the failed repo; main() returns 0 and saves the
    healthy repo's advanced watermark alongside the failed repo's
    unchanged one.
    """

    def test_list_failure_skips_repo_watermark_untouched(self):
        gh = ListFailingGh(
            issues={REPO: [9106]},
            timelines={(REPO, 9106): [close_event(BOT, "2026-11-13T03:04:00Z")]},
            sub_issues={(REPO, 9106): 6},
            list_fail_repos={REPO},
        )
        actions, watermark = wd.process_repo(gh, REPO, "2026-11-01T00:00:00Z")
        self.assertEqual(actions, [])
        self.assertEqual(watermark, "2026-11-01T00:00:00Z")
        self.assertEqual(gh.calls, [])

    def test_list_failure_does_not_block_other_repos(self):
        import tempfile

        other = "developing-today-forks/opencode"
        gh = ListFailingGh(
            issues={other: [9106]},
            timelines={(other, 9106): [close_event(BOT, "2026-11-13T03:04:00Z")]},
            sub_issues={(other, 9106): 6},
            list_fail_repos={REPO},
        )
        real_client = wd.GhClient
        wd.GhClient = lambda: gh
        try:
            with tempfile.TemporaryDirectory() as td:
                state_path = str(Path(td) / "state.json")
                rc = wd.main(["--state", state_path, "--repo", REPO, "--repo", other])
                saved = wd.load_state(state_path)
        finally:
            wd.GhClient = real_client
        self.assertEqual(rc, 0)
        # The healthy repo was swept and its watermark advanced...
        self.assertEqual(saved.get(other), "2026-11-13T03:04:00Z")
        self.assertIn(("reopen", other, 9106), gh.calls)
        # ...while the failed repo kept its (absent) watermark, so
        # its closes are all re-offered next run.
        self.assertIsNone(saved.get(REPO))


class TimelinePaginationTests(unittest.TestCase):
    """#18190 defect 2, timeline level: the issue timeline is
    chronological, so page 1 alone holds the oldest events. On an
    issue with more than 100 timeline events the close event sits
    on a later page; reading only page 1 makes latest_close find
    no close, the issue is silently skipped as unexaminable, and
    the watermark can still advance past its close on other
    issues' evidence.

    #23235: the traversal must be cursor-based — the #18190 offset
    walk (?page=N) 422s on a large result set, like the
    recently-closed list (#23224), so no `page` parameter may be
    sent at all.

    Oracle: GhClient.timeline reads every page through --paginate,
    and the close event from the later page is visible to
    latest_close.
    """

    def test_timeline_reads_every_page(self):
        captured = {}
        filler = {"event": "labeled", "created_at": "2026-11-13T00:00:00Z"}

        class Stdout:
            def __init__(self, stdout):
                self.stdout = stdout

        class PagingGh(wd.GhClient):
            def run(self, args, check=True):
                captured["args"] = args
                # Simulate gh --paginate concatenating two pages:
                # 100 filler events, then the close event.
                payload = [dict(filler) for _ in range(100)]
                payload.append(
                    close_event(BOT, "2026-11-13T03:04:00Z")
                )
                return Stdout(json.dumps(payload))

        events = PagingGh().timeline(REPO, 9106)
        self.assertIn("--paginate", captured["args"])
        path = captured["args"][-1]
        params = urllib.parse.parse_qs(path.split("?", 1)[1])
        self.assertNotIn("page", params)
        self.assertEqual(len(events), 101)
        close = wd.latest_close(events)
        self.assertIsNotNone(close)
        self.assertEqual(close[0], "2026-11-13T03:04:00Z")
        self.assertEqual(close[1], BOT)


class KillGh(FlakyGh):
    """FlakyGh whose timeline read raises KeyboardInterrupt for the
    given issue numbers while armed — a run killed mid-sweep (the
    2026-12-12 catch-up run died to a sandbox restart 25 minutes
    in). Disarm by clearing kill_on."""

    def __init__(self, *a, kill_on=(), **kw):
        super().__init__(*a, **kw)
        self.kill_on = set(kill_on)

    def timeline(self, repo, number):
        if number in self.kill_on:
            self.timeline_calls.append(number)
            raise KeyboardInterrupt
        return super().timeline(repo, number)


class CheckpointTests(unittest.TestCase):
    """Checkpointing (this fix): process_repo reports the running
    watermark through on_progress after every issue, and main()
    persists it, so a run killed mid-repo resumes from the last
    examined close instead of the repo's starting watermark — the
    pre-fix catch-up sweep examined ~220 closes in 25 minutes and
    a sandbox restart lost every one of them.

    Oracle: a checkpoint never advances past a close that has not
    been examined (the list is sorted by updated_at, not
    closed_at), never moves backward, and a killed run's state
    file lets the next run skip the closes already handled.
    """

    def test_checkpoints_never_pass_an_unexamined_close(self):
        # Issue A is listed first (later updated_at) but closed
        # LATER than issue B: after examining A, the checkpoint
        # must stop one second before B's still-unexamined close.
        t1 = "2026-11-13T01:00:00Z"
        t3 = "2026-11-13T03:00:00Z"
        gh = FlakyGh(
            issues={REPO: [9106, 9200]},
            timelines={
                (REPO, 9106): [close_event(HUMAN, t3)],
                (REPO, 9200): [close_event(HUMAN, t1)],
            },
            sub_issues={},
            closed_ats={9106: t3, 9200: t1},
        )
        seen = []
        _, watermark = wd.process_repo(
            gh, REPO, "2026-11-13T00:00:00Z", on_progress=seen.append
        )
        self.assertEqual(seen, ["2026-11-13T00:59:59Z", t3])
        self.assertEqual(watermark, t3)

    def test_killed_run_resumes_from_checkpoint(self):
        import tempfile

        t1 = "2026-11-13T01:00:00Z"
        t2 = "2026-11-13T02:00:00Z"
        t3 = "2026-11-13T03:00:00Z"
        gh = KillGh(
            issues={REPO: [1, 2, 3]},
            timelines={
                (REPO, 1): [close_event(BOT, t1)],
                (REPO, 2): [close_event(BOT, t2)],
                (REPO, 3): [close_event(BOT, t3)],
            },
            sub_issues={(REPO, 1): 1, (REPO, 2): 1, (REPO, 3): 1},
            closed_ats={1: t1, 2: t2, 3: t3},
            kill_on={3},
        )
        real_client = wd.GhClient
        wd.GhClient = lambda: gh
        try:
            with tempfile.TemporaryDirectory() as td:
                state_path = str(Path(td) / "state.json")
                with self.assertRaises(KeyboardInterrupt):
                    wd.main(["--state", state_path, "--repo", REPO])
                # Issues 1 and 2 were reopened, and the state file
                # holds the checkpoint at issue 2's close.
                self.assertEqual(
                    [c[2] for c in gh.calls if c[0] == "reopen"], [1, 2]
                )
                self.assertEqual(wd.load_state(state_path).get(REPO), t2)

                # Second run from the checkpointed state: issues 1
                # and 2 are not re-reopened, issue 3 is examined
                # exactly once and reopened, watermark completes.
                gh.kill_on = set()
                gh.calls = []
                gh.timeline_calls = []
                self.assertEqual(
                    wd.main(["--state", state_path, "--repo", REPO]), 0
                )
                self.assertEqual(gh.timeline_calls.count(3), 1)
                self.assertEqual(
                    [c[2] for c in gh.calls if c[0] == "reopen"], [3]
                )
                self.assertEqual(wd.load_state(state_path).get(REPO), t3)
        finally:
            wd.GhClient = real_client

    def test_skipped_issue_caps_checkpoint_at_incoming_watermark(self):
        # Same fixture shape as the final-watermark skip test: the
        # persistently skipped close caps every checkpoint at the
        # incoming watermark, exactly as it caps the final one.
        watermark = "2026-11-13T00:00:00Z"
        gh = FlakyGh(
            issues={REPO: [9106, 9200]},
            timelines={
                (REPO, 9106): [close_event(BOT, "2026-11-13T03:04:00Z")],
                (REPO, 9200): [close_event(BOT, "2026-11-13T04:04:00Z")],
            },
            sub_issues={(REPO, 9106): 6, (REPO, 9200): 2},
            fail_always={9106},
            closed_ats={
                9106: "2026-11-13T03:04:00Z",
                9200: "2026-11-13T04:04:00Z",
            },
        )
        seen = []
        actions, new_watermark = wd.process_repo(
            gh, REPO, watermark, on_progress=seen.append
        )
        self.assertEqual([a["issue"] for a in actions], [9200])
        self.assertEqual(new_watermark, watermark)
        self.assertTrue(seen)
        self.assertTrue(all(cp == watermark for cp in seen))

    def test_old_retouched_close_never_moves_checkpoint_backward(self):
        # A late list entry whose close predates the watermark (an
        # old close re-touched by later activity) is out of scope:
        # it neither caps the checkpoint nor drags it backward.
        watermark = "2026-11-13T00:00:00Z"
        t_new = "2026-11-14T05:00:00Z"
        t_old = "2026-11-12T05:00:00Z"
        gh = FlakyGh(
            issues={REPO: [1, 2]},
            timelines={
                (REPO, 1): [close_event(BOT, t_new)],
                (REPO, 2): [close_event(BOT, t_old)],
            },
            sub_issues={(REPO, 1): 0, (REPO, 2): 0},
            closed_ats={1: t_new, 2: t_old},
        )
        seen = []
        _, new_watermark = wd.process_repo(
            gh, REPO, watermark, on_progress=seen.append
        )
        self.assertEqual(new_watermark, t_new)
        self.assertTrue(seen)
        self.assertTrue(all(cp == t_new for cp in seen))


if __name__ == "__main__":
    unittest.main(verbosity=2)
