#!/usr/bin/env python3
"""Coordination tests for the op-bws-reconcile runner (code#17142).

Everything runs offline: an in-memory comment store stands in for the
#13948 coordination issue, and the store loaders are stubbed, so no secret
store, no value and no GitHub write is touched. The #17142 acceptance
demonstration is here by name: two overlapping --apply invocations leave
exactly one writer, and the other stands down cleanly.
"""

import contextlib
import datetime
import io
import sys
import threading
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import op_bws_reconcile as r  # noqa: E402

T0 = datetime.datetime(2026, 12, 3, 4, 0, 0, tzinfo=datetime.timezone.utc)


class MemoryStore:
    """Issue comments with GitHub's ordering: monotonic ids, second stamps."""

    def __init__(self, clock):
        self.clock = clock
        self.comments = []
        self.lock = threading.Lock()
        self.next_id = 1000

    def list_since(self, since):
        with self.lock:
            return [
                dict(c) for c in self.comments if r.parse_iso(c["updated_at"]) >= since
            ]

    def post(self, body):
        with self.lock:
            self.next_id += 1
            stamp = r.iso(self.clock())
            c = {
                "id": self.next_id,
                "created_at": stamp,
                "updated_at": stamp,
                "body": body,
            }
            self.comments.append(c)
            return dict(c)

    def edit(self, comment_id, body):
        with self.lock:
            for c in self.comments:
                if c["id"] == comment_id:
                    c["body"] = body
                    c["updated_at"] = r.iso(self.clock())
                    return True
            return False

    def kinds(self):
        return [r.MARKER_RE.search(c["body"]).group(1) for c in self.comments]


def fixed(ts):
    return lambda: ts


class Clock:
    """A settable clock shared by the store and the runner under test."""

    def __init__(self, now):
        self.now = now

    def __call__(self):
        return self.now


class LiveMarkerTests(unittest.TestCase):
    def comment(self, cid, kind, run_id, created):
        return {
            "id": cid,
            "created_at": r.iso(created),
            "body": f"<!-- op-bws-reconcile:{kind} v1 run={run_id} -->\nx",
        }

    def test_fresh_marker_is_live(self):
        c = self.comment(1, "marker", "aa", T0)
        self.assertEqual(r.live_markers([c], T0 + datetime.timedelta(minutes=59)), [c])

    def test_marker_older_than_ttl_is_ignored(self):
        c = self.comment(1, "marker", "aa", T0)
        self.assertEqual(r.live_markers([c], T0 + datetime.timedelta(minutes=60)), [])

    def test_completion_record_retires_the_marker(self):
        done = self.comment(1, "done", "aa", T0)
        self.assertEqual(r.live_markers([done], T0), [])
        marker = self.comment(2, "marker", "bb", T0)
        later = self.comment(3, "stood-down", "bb", T0)
        self.assertEqual(r.live_markers([marker, later], T0), [])

    def test_unrelated_comments_are_ignored(self):
        c = {"id": 1, "created_at": r.iso(T0), "body": "census note"}
        self.assertEqual(r.live_markers([c], T0), [])

    def test_order_is_created_at_then_id(self):
        a = self.comment(9, "marker", "aa", T0)
        b = self.comment(4, "marker", "bb", T0)
        c = self.comment(1, "marker", "cc", T0 + datetime.timedelta(seconds=1))
        got = r.live_markers([c, a, b], T0 + datetime.timedelta(seconds=2))
        self.assertEqual([x["id"] for x in got], [4, 9, 1])


class AcquireTests(unittest.TestCase):
    def test_overlapping_invocations_leave_exactly_one_writer(self):
        store = MemoryStore(fixed(T0))
        # Both seats finish the step-1 read before either posts, and both
        # markers exist before either re-reads: the worst-case overlap.
        read = threading.Barrier(2)
        posted = threading.Barrier(2)
        real_list, real_post = store.list_since, store.post
        first_read = threading.local()

        def list_then_wait(since):
            items = real_list(since)
            if not getattr(first_read, "done", False):
                first_read.done = True
                read.wait(timeout=5)
            return items

        def post_then_wait(body):
            c = real_post(body)
            posted.wait(timeout=5)
            return c

        store.list_since = list_then_wait
        store.post = post_then_wait
        results = {}

        def seat(name):
            results[name] = r.acquire(store, f"{name}-0000", name, now=fixed(T0))

        threads = [threading.Thread(target=seat, args=(n,)) for n in ("aa", "bb")]
        for t in threads:
            t.start()
        for t in threads:
            t.join(timeout=10)

        winners = [n for n, (mine, _) in results.items() if mine is not None]
        self.assertEqual(len(winners), 1, results)
        self.assertEqual(sorted(store.kinds()), ["marker", "stood-down"])
        loser = "bb" if winners == ["aa"] else "aa"
        self.assertIn("won the overlap", results[loser][1])
        # The winner is the oldest marker by (created_at, id).
        live = r.live_markers(store.comments, T0)
        self.assertEqual(live[0]["id"], results[winners[0]][0]["id"])

    def test_late_arrival_stands_down_without_posting(self):
        clock = Clock(T0)
        store = MemoryStore(clock)
        first, _ = r.acquire(store, "aa-0000", "aa", now=clock)
        self.assertIsNotNone(first)
        clock.now = T0 + datetime.timedelta(minutes=5)
        second, reason = r.acquire(store, "bb-0000", "bb", now=clock)
        self.assertIsNone(second)
        self.assertIn("is fresh", reason)
        self.assertEqual(len(store.comments), 1)

    def test_completed_pass_lets_the_next_seat_write(self):
        clock = Clock(T0)
        store = MemoryStore(clock)
        first, _ = r.acquire(store, "aa-0000", "aa", now=clock)
        self.assertTrue(
            r.release(
                store, first, "aa-0000", "aa", "converged", {"pairs": 3}, now=clock
            )
        )
        clock.now = T0 + datetime.timedelta(minutes=5)
        second, _ = r.acquire(store, "bb-0000", "bb", now=clock)
        self.assertIsNotNone(second)

    def test_stale_marker_does_not_block(self):
        clock = Clock(T0)
        store = MemoryStore(clock)
        r.acquire(store, "aa-0000", "aa", now=clock)
        clock.now = T0 + datetime.timedelta(minutes=61)
        second, _ = r.acquire(store, "bb-0000", "bb", now=clock)
        self.assertIsNotNone(second)


class MainTests(unittest.TestCase):
    def stub_pass(self):
        classified = {
            "pairs": 2,
            "identical": 1,
            "anchor_refresh": [],
            "anchor_withheld": ["held.one"],
            "copy_to_op": ["one.sided"],
            "copy_to_bws": [],
            "prop_to_op": [],
            "prop_to_bws": ["commandcode.api-key"],
            "holds": [],
            "noncomparable": [],
        }
        return [
            mock.patch.object(r, "load_bws", return_value={}),
            mock.patch.object(r, "load_op", return_value={}),
            mock.patch.object(r, "classify", return_value=classified),
        ]

    def run_main(self, argv, store):
        out = io.StringIO()
        with contextlib.ExitStack() as stack:
            for p in self.stub_pass():
                stack.enter_context(p)
            apply = stack.enter_context(
                mock.patch.object(
                    r, "apply_copies_to_op", return_value=(["one.sided"], [])
                )
            )
            stack.enter_context(mock.patch.object(r, "utcnow", return_value=T0))
            stack.enter_context(contextlib.redirect_stdout(out))
            rc = r.main(argv, store=store)
        return rc, apply, out.getvalue()

    def test_dry_run_posts_no_marker(self):
        store = MemoryStore(fixed(T0))
        rc, apply, _ = self.run_main([], store)
        self.assertEqual(rc, 0)
        apply.assert_not_called()
        self.assertEqual(store.comments, [])

    def test_apply_writes_then_replaces_marker_with_counts_only_record(self):
        store = MemoryStore(fixed(T0))
        rc, apply, out = self.run_main(["--apply", "--seat", "seat-a"], store)
        self.assertEqual(rc, 0)
        apply.assert_called_once()
        self.assertIn("coordination: acquired", out)
        self.assertEqual(store.kinds(), ["done"])
        record = store.comments[0]["body"]
        self.assertIn("converged", record)
        self.assertIn("landed 1", record)
        # Records name no secret: only counts, the seat and the run id.
        for name in ("one.sided", "held.one", "commandcode.api-key"):
            self.assertNotIn(name, record)

    def test_apply_stands_down_without_writing_when_another_seat_holds(self):
        store = MemoryStore(fixed(T0))
        r.acquire(store, "aa-0000", "seat-a", now=fixed(T0))
        rc, apply, out = self.run_main(["--apply", "--seat", "seat-b"], store)
        self.assertEqual(rc, 0)
        apply.assert_not_called()
        self.assertIn("standing down", out)
        self.assertEqual(store.kinds(), ["marker"])

    def test_failed_pass_still_retires_the_marker(self):
        store = MemoryStore(fixed(T0))
        with (
            self.assertRaises(SystemExit),
            mock.patch.object(
                r, "load_bws", side_effect=SystemExit("bws secret list failed rc=1")
            ),
            mock.patch.object(r, "utcnow", return_value=T0),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            r.main(["--apply", "--seat", "seat-a"], store=store)
        self.assertEqual(store.kinds(), ["done"])
        self.assertIn("stopped before completing", store.comments[0]["body"])


if __name__ == "__main__":
    unittest.main()
