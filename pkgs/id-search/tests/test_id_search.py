import json
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from id_search import (  # noqa: E402
    ArtifactStore,
    ColabBatchQueue,
    EmbeddedTraceSink,
    HeldError,
    Hit,
    LunaHooks,
    RequestorCache,
    RequestorContext,
    StoredTraceSink,
    Worker,
    aggregate,
    build_embed_command,
    build_search_command,
    classify,
    embed_directory,
    search,
    search_directory,
    term_weights,
)
from id_search.dirsearch import main as dir_main  # noqa: E402


class TestClassify(unittest.TestCase):
    def test_iso_datetime_all_parts(self):
        c = classify("2027-01-02T12:26:13")  # a Saturday
        self.assertEqual(
            (c.type, c.year, c.month, c.day, c.hour, c.minute, c.dow),
            ("datetime", 2027, 1, 2, 12, 26, 5),
        )
        self.assertEqual(c.dow_name, "saturday")

    def test_datetime_object(self):
        c = classify(datetime(2026, 12, 25, 9, 5))
        self.assertEqual(
            (c.type, c.hour, c.minute, c.dow_name), ("datetime", 9, 5, "friday")
        )

    def test_date_in_text_and_time_ampm(self):
        c = classify("meet 2027-03-04 at 3:30 PM")
        self.assertEqual(
            (c.type, c.month, c.day, c.hour, c.minute), ("datetime", 3, 4, 15, 30)
        )

    def test_weekday_only(self):
        c = classify("next Tuesday please")
        self.assertEqual((c.type, c.dow, c.year), ("weekday", 1, None))

    def test_types(self):
        self.assertEqual(classify("https://example.com/x").type, "url")
        self.assertEqual(classify("repo:owner/name").type, "id")
        self.assertEqual(classify("42.5").type, "number")
        self.assertEqual(classify("").type, "empty")
        self.assertEqual(classify(None).type, "empty")
        self.assertEqual(classify("hello world").type, "text")

    def test_invalid_date_falls_through(self):
        self.assertEqual(classify("2027-02-30").type, "text")

    def test_dict_timestamp_field(self):
        self.assertEqual(
            classify({"timestamp": "2027-01-01", "type": "x"}).type, "date"
        )


class TestQueueAndArtifacts(unittest.TestCase):
    def test_auto_queue_seals_held_never_releases(self):
        q = ColabBatchQueue(batch_size=2)
        b1 = q.auto_enqueue("a")
        self.assertEqual(b1.state, "open")
        b2 = q.auto_enqueue("b")
        self.assertIs(b1, b2)
        self.assertEqual(b2.state, "held")
        with self.assertRaises(HeldError):
            q.release(b2.id)  # not manual
        self.assertEqual(q.release(b2.id, manual=True).state, "released")
        self.assertEqual(q.complete(b2.id).state, "completed")

    def test_seal_and_double_release(self):
        q = ColabBatchQueue(batch_size=10)
        q.auto_enqueue("x")
        batch = q.seal()
        self.assertEqual(batch.state, "held")
        q.release(batch.id, manual=True)
        with self.assertRaises(HeldError):
            q.release(batch.id, manual=True)

    def test_artifact_store_content_addressed_dedupe(self):
        with tempfile.TemporaryDirectory() as d:
            store = ArtifactStore(d)
            a = store.put({"b": 1, "a": 2})
            self.assertEqual(a, store.put({"a": 2, "b": 1}))  # canonical, deduped
            self.assertEqual(len(store.ids()), 1)
            self.assertEqual(store.get_json(a), {"a": 2, "b": 1})
            self.assertIn(a, store)
            self.assertNotIn("0" * 64, store)
            self.assertFalse(store.exists("not-a-hash"))

    def test_artifacts_independent_of_queue(self):
        with tempfile.TemporaryDirectory() as d:
            store, q = ArtifactStore(d), ColabBatchQueue(batch_size=1)
            worker = Worker(queue=q, artifact_store=store)
            result = worker.handle("some searchable text")
            self.assertTrue(result["queued"])
            self.assertEqual(result["batch_state"], "held")
            q.clear()
            self.assertEqual(q.batches(), [])
            self.assertIn(result["artifact_id"], store)  # survives queue clear

    def test_worker_datetime_not_queued(self):
        q = ColabBatchQueue(batch_size=1)
        result = Worker(queue=q).handle("2027-01-02 10:00")
        self.assertFalse(result["queued"])
        self.assertEqual(result["classification"]["dow_name"], "saturday")


class TestRequestor(unittest.TestCase):
    def full(self):
        return RequestorContext.from_sources(
            "drew",
            profile={"tz": "America/Chicago", "location": "Osseo, WI"},
            browser={"tz": "America/New_York"},
            ip_geo={
                "country": "US",
                "tz": "America/Denver",
                "state": "CO",
                "city": "Denver",
            },
        )

    def test_primary_pref_profile_over_browser_over_ip(self):
        ctx = self.full()
        self.assertEqual(
            (ctx.primary_tz, ctx.primary_tz_source), ("America/Chicago", "profile")
        )
        self.assertEqual(
            (ctx.primary_location, ctx.primary_location_source),
            ("Osseo, WI", "profile"),
        )

    def test_primary_falls_back_browser_then_ip(self):
        ctx = RequestorContext.from_sources(
            browser={"tz": "Europe/Paris"},
            ip_geo={"country": "FR", "tz": "UTC", "city": "Lyon"},
        )
        self.assertEqual(
            (ctx.primary_tz, ctx.primary_tz_source), ("Europe/Paris", "browser")
        )
        self.assertEqual(ctx.primary_location, "Lyon, FR")
        ip_only = RequestorContext.from_sources(
            ip_geo={
                "country": "US",
                "tz": "America/Denver",
                "state": "CO",
                "city": "Denver",
            }
        )
        self.assertEqual(
            (ip_only.primary_tz, ip_only.primary_tz_source),
            ("America/Denver", "ip_geo"),
        )
        self.assertEqual(ip_only.primary_location, "Denver, CO, US")

    def test_attach_all_sources(self):
        attached = self.full().attach({"q": 1})["requestor"]
        self.assertEqual(attached["browser"]["tz"], "America/New_York")  # not dropped
        self.assertEqual(attached["ip_geo"]["city"], "Denver")
        self.assertEqual(attached["profile"]["location"], "Osseo, WI")
        self.assertEqual(attached["primary"]["tz"], "America/Chicago")

    def test_cache_ttl_metrics_leaderboard(self):
        now = [0.0]
        cache = RequestorCache(ttl_seconds=10, clock=lambda: now[0])
        loads = []
        loader = lambda rid: loads.append(rid) or {"id": rid}  # noqa: E731
        cache.get_metadata("a", loader)
        cache.get_metadata("a", loader)
        self.assertEqual(len(loads), 1)  # cached
        now[0] = 11.0
        cache.get_metadata("a", loader)
        self.assertEqual(len(loads), 2)  # expired, reloaded
        cache.record("a", "searches", 3)
        cache.record("b", "searches", 5)
        cache.record("a", "hits", 9)
        board = cache.leaderboard("searches")
        self.assertEqual(
            [(r["requestor_id"], r["rank"]) for r in board], [("b", 1), ("a", 2)]
        )
        self.assertEqual(cache.metrics("a"), {"searches": 3, "hits": 9})


class TestAggregate(unittest.TestCase):
    def test_dedupe_rrf_across_venues(self):
        hits = aggregate(
            {
                "id": [{"id": "x", "title": "X"}, {"id": "y", "title": "Y"}],
                "atlas": [{"id": "y"}, {"id": "z"}],
                "own": [{"id": "x"}],  # alias for own_graph
                "peer_graph": [{"id": "x"}],
            }
        )
        by_id = {h.id: h for h in hits}
        self.assertEqual(len(hits), 3)  # deduped
        self.assertEqual(by_id["x"].venues, ["id", "own_graph", "peer_graph"])
        self.assertAlmostEqual(by_id["x"].rrf_score, 3 / 61)
        self.assertAlmostEqual(by_id["y"].rrf_score, 1 / 62 + 1 / 61)
        self.assertEqual(hits[0].id, "x")

    def test_all_venues_and_unknown_venue(self):
        for venue in (
            "id",
            "atlas",
            "graph",
            "own_graph",
            "additional_graph",
            "peer_graph",
        ):
            self.assertEqual(aggregate({venue: [{"id": "1"}]})[0].venues, [venue])
        with self.assertRaises(ValueError):
            aggregate({"nope": [{"id": "1"}]})

    def test_ubiquitous_term_dampened_vs_discriminative(self):
        corpus = [Hit(id=str(i), text="license mit chess") for i in range(9)]
        corpus.append(Hit(id="star", text="license mit grandmaster player"))
        weights = term_weights("license player", corpus)
        self.assertLess(weights["license"], weights["player"] / 5)

    def test_dampening_changes_ranking(self):
        # Both rank 1 in their venue; only the discriminative-term hit boosts.
        hits = aggregate(
            {
                "id": [{"id": "generic", "text": "license"}],
                "atlas": [{"id": "specific", "text": "license player"}],
                "graph": [
                    {"id": "filler1", "text": "license"},
                    {"id": "filler2", "text": "license"},
                ],
            },
            query="license player",
        )
        self.assertEqual(hits[0].id, "specific")


class TestLunaTraceSearch(unittest.TestCase):
    VENUES = {
        "id": [{"id": "1", "title": "One"}],
        "atlas": [{"id": "2", "title": "Two"}],
    }

    def test_luna_opt_in_only(self):
        calls = []
        hooks = LunaHooks(
            preprocess=lambda q, c: calls.append("pre") or q.upper(),
            rerank=lambda h, q, c: calls.append("re") or list(reversed(h)),
        )  # supplied but NOT enabled
        result = search("hello", self.VENUES, luna=hooks)
        self.assertEqual(calls, [])
        self.assertEqual(result["effective_query"], "hello")
        hooks.enabled = True
        result = search("hello", self.VENUES, luna=hooks)
        self.assertEqual(calls, ["pre", "re"])
        self.assertEqual(result["effective_query"], "HELLO")
        self.assertEqual(result["hits"][0]["id"], "2")  # reranked

    def test_trace_stored_and_embedded(self):
        with tempfile.TemporaryDirectory() as d:
            store = ArtifactStore(Path(d) / "artifacts")
            sink = StoredTraceSink(Path(d) / "traces.jsonl", artifact_store=store)
            cache = RequestorCache()
            ctx = RequestorContext.from_sources(
                "drew", profile={"tz": "America/Chicago"}
            )
            result = search(
                "chess",
                self.VENUES,
                requestor=ctx,
                cache=cache,
                stored_sink=sink,
                embedded_sink=EmbeddedTraceSink(dim=16),
            )
            stored = sink.read_all()
            self.assertEqual(len(stored), 1)
            self.assertEqual(stored[0]["trace_id"], result["trace_id"])
            self.assertIn(result["trace_ref"]["artifact_id"], store)
            self.assertEqual(result["_trace"]["trace_id"], result["trace_id"])
            self.assertEqual(len(result["_trace"]["query_embedding"]), 16)
            self.assertEqual(result["requestor"]["primary"]["tz"], "America/Chicago")
            self.assertEqual(cache.metrics("drew"), {"searches": 1, "hits": 2})

    def test_callable_venue_gets_query(self):
        seen = []
        result = search("q1", {"graph": lambda q: seen.append(q) or [{"id": "g"}]})
        self.assertEqual(seen, ["q1"])
        self.assertEqual(result["hits"][0]["venues"], ["graph"])


class TestDirSearch(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        (root / "a.md").write_text("the grandmaster player\nlicense mit\n")
        (root / "b.txt").write_text("license apache\nnothing else\n")
        (root / "c.bin").write_text("grandmaster\n")  # suffix excluded
        self.root = root

    def tearDown(self):
        self.tmp.cleanup()

    def test_search_directory(self):
        hits = search_directory(self.root, "grandmaster player")
        self.assertEqual(len(hits), 1)
        self.assertEqual((hits[0]["line"], hits[0]["score"]), (1, 1.0))
        self.assertEqual(len(search_directory(self.root, "license")), 2)

    def test_embed_directory(self):
        records = embed_directory(self.root, dim=32)
        self.assertEqual(len(records), 2)
        self.assertTrue(
            all(len(r["embedding"]) == 32 and len(r["id"]) == 64 for r in records)
        )
        self.assertEqual(records, embed_directory(self.root, dim=32))  # deterministic

    def test_command_helpers_and_cli(self):
        self.assertEqual(
            build_search_command(self.root, "a b", python="py"),
            [
                "py",
                "-m",
                "id_search.dirsearch",
                "search",
                str(self.root),
                "a b",
                "--limit",
                "50",
            ],
        )
        self.assertEqual(
            build_embed_command(self.root, dim=8, python="py")[-2:], ["--dim", "8"]
        )
        # In-process CLI entry point.
        import io
        from contextlib import redirect_stdout

        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(dir_main(["search", str(self.root), "license"]), 0)
        self.assertEqual(len(out.getvalue().strip().splitlines()), 2)
        # Real subprocess via the built command (PYTHONPATH=src).
        import os

        env = {
            **os.environ,
            "PYTHONPATH": str(Path(__file__).resolve().parents[1] / "src"),
        }
        proc = subprocess.run(
            build_embed_command(self.root, dim=4),
            capture_output=True,
            text=True,
            env=env,
            check=True,
        )
        lines = [json.loads(line) for line in proc.stdout.splitlines()]
        self.assertEqual(len(lines), 2)
        self.assertTrue(all(len(r["embedding"]) == 4 for r in lines))


if __name__ == "__main__":
    unittest.main()
