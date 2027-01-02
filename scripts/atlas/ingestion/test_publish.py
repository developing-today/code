#!/usr/bin/env python3
"""Tests for the shard-landing writer (#35226).

Oracles, per the testing doctrine:
* chunking: the pieces partition the source text exactly (join == input);
* landing: a hand-built three-store SQLite fixture shaped like the
  live shard/content/keyword schemas — after land(), the keyword
  store's FTS5 index (the fan-out's own branch surface) must return
  the landed chunk, the content store must hydrate it by id, and the
  shard manifest must equal the live chunk count;
* idempotence: landing the same delta twice lands zero the second
  time (content_hash anti-join is the published ledger);
* id allocation: ids are strictly above every store's prior MAX(id)
  and never reused across runs (global-uniqueness invariant);
* secret-like records are skipped whole, never landed;
* pagination/watermark: merged oldest-first across endpoints, every
  page fetched, watermark never jumps over an untaken record;
* batching: landing N records costs O(N/BATCH) pipeline calls per
  store, not O(N) round-trips (counting-wrapper oracle), and every
  chunk still lands exactly once;
* census freshness: census reports the stored watermark (the hourly
  loop's currency oracle), and reports None — never raises — before
  any watermark table exists.
"""

import unittest

import publish
from publish import Record, SqliteDB, chunk_text, land

CHUNKS = """CREATE TABLE chunks (id INTEGER PRIMARY KEY, message_id TEXT NOT NULL,
  chunk_idx INTEGER, text TEXT NOT NULL, content_hash TEXT UNIQUE NOT NULL,
  sensitivity TEXT)"""


def make_stores():
    shard, content, keyword = SqliteDB(), SqliteDB(), SqliteDB()
    shard.execute(CHUNKS)
    shard.execute(
        f"CREATE TABLE {publish.VEC_TABLE} "
        "(chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL)"
    )
    shard.execute("""CREATE TABLE chunk_occurrences (
      shard_chunk_id INTEGER NOT NULL, canonical_hash TEXT NOT NULL,
      source TEXT NOT NULL, span_start INTEGER NOT NULL,
      span_end INTEGER NOT NULL, observed_at TEXT NOT NULL,
      PRIMARY KEY (shard_chunk_id, source, span_start))""")
    shard.execute('CREATE TABLE atlas_manifest ("key" TEXT PRIMARY KEY, value TEXT)')
    shard.execute("INSERT INTO atlas_manifest VALUES ('expected_chunks', '1')")
    shard.execute("INSERT INTO chunks VALUES (41, 'm0', 0, 'old', 'h0', 'personal')")
    for db in (content, keyword):
        db.execute(CHUNKS)
        db.execute("""CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT,
          client TEXT, created_at TEXT)""")
        db.execute("""CREATE TABLE messages (id TEXT PRIMARY KEY,
          session_id TEXT, role TEXT, text TEXT, created_at TEXT)""")
        db.execute("""CREATE TABLE session_labels (session_id TEXT PRIMARY KEY,
          kind TEXT, topics TEXT, projects TEXT, sensitivity TEXT)""")
        db.execute("INSERT INTO chunks VALUES (97, 'm0', 0, 'old', 'h0', 'personal')")
    keyword.execute("CREATE VIRTUAL TABLE chunks_fts USING fts5(text)")
    return shard, content, keyword


def rec(text="hello atlas delta", sid="github:o/r#1:body:t"):
    return Record(
        source="github:o/r",
        source_id=sid,
        session_id="github:o/r#1",
        title="t",
        role="user",
        text=text,
        created_at="2027-01-02T00:00:00Z",
        updated_at="2027-01-02T00:00:00Z",
    )


class Chunking(unittest.TestCase):
    def test_pieces_partition_text_exactly(self):
        text = "\n".join(f"line {i} " + "x" * 90 for i in range(200)) + "\n"
        pieces = chunk_text(text, max_chars=1000)
        self.assertEqual("".join(pieces), text)  # partition oracle
        self.assertTrue(all(len(p) <= 1000 for p in pieces))

    def test_overlong_line_hard_splits(self):
        pieces = chunk_text("y" * 2500, max_chars=1000)
        self.assertEqual("".join(pieces), "y" * 2500)


class Landing(unittest.TestCase):
    def test_land_then_searchable_and_hydratable(self):
        shard, content, keyword = make_stores()
        stats = land([rec()], shard, content, keyword)
        self.assertEqual(stats["chunks_new"], 1)
        self.assertEqual(stats["vec_pending"], 1)
        # FTS oracle: the keyword branch surface finds the delta.
        hits = keyword.execute(
            "SELECT rowid FROM chunks_fts WHERE chunks_fts MATCH 'delta'"
        )
        self.assertEqual(len(hits), 1)
        cid = hits[0]["rowid"]
        self.assertGreater(cid, 97)  # above every store's prior MAX(id)
        # Hydration oracle: content store joins chunk -> message -> session.
        rows = content.execute(
            "SELECT s.title FROM chunks c JOIN messages m ON m.id = c.message_id "
            "JOIN sessions s ON s.id = m.session_id WHERE c.id = ?",
            [cid],
        )
        self.assertEqual(rows[0]["title"], "t")
        # Manifest oracle: expected_chunks == live count.
        man = shard.execute(
            "SELECT value FROM atlas_manifest WHERE \"key\" = 'expected_chunks'"
        )
        live = shard.execute("SELECT COUNT(*) AS n FROM chunks")[0]["n"]
        self.assertEqual(int(man[0]["value"]), live)

    def test_second_land_is_zero_and_ids_not_reused(self):
        shard, content, keyword = make_stores()
        land([rec()], shard, content, keyword)
        again = land([rec()], shard, content, keyword)
        self.assertEqual(again["chunks_new"], 0)  # anti-join oracle
        self.assertEqual(again["chunks_existing"], 1)
        land(
            [rec("another delta entirely", "github:o/r#2:body:t")],
            shard,
            content,
            keyword,
        )
        ids = [
            r["id"]
            for r in shard.execute("SELECT id FROM chunks WHERE id > 41 ORDER BY id")
        ]
        self.assertEqual(len(ids), len(set(ids)))
        self.assertTrue(all(i > 97 for i in ids))

    def test_secret_like_record_skipped_whole(self):
        shard, content, keyword = make_stores()
        stats = land([rec("token ghp_" + "A" * 30)], shard, content, keyword)
        self.assertEqual(stats["skipped_secret_like"], 1)
        self.assertEqual(stats["chunks_new"], 0)

    def test_dry_run_writes_nothing(self):
        shard, content, keyword = make_stores()
        stats = land([rec()], shard, content, keyword, dry_run=True)
        self.assertEqual(stats["chunks_new"], 1)
        self.assertEqual(shard.execute("SELECT COUNT(*) AS n FROM chunks")[0]["n"], 1)


class CountingDB:
    """Wraps a store, counting pipeline round-trips."""

    def __init__(self, inner):
        self.inner = inner
        self.calls = 0
        self.stmts = 0

    def execute(self, sql, args=None):
        self.calls += 1
        self.stmts += 1
        return self.inner.execute(sql, args)

    def execute_many(self, stmts):
        self.calls += 1
        self.stmts += len(stmts)
        return self.inner.execute_many(stmts)


class Batching(unittest.TestCase):
    def test_land_batches_pipeline_calls(self):
        shard, content, keyword = make_stores()
        wrapped = [CountingDB(db) for db in (shard, content, keyword)]
        records = [rec(f"batch delta {i}", f"github:o/r#{i}:body:t") for i in range(50)]
        stats = land(records, *wrapped)
        self.assertEqual(stats["chunks_new"], 50)
        for db in wrapped:
            # Batching oracle: far fewer round-trips than statements.
            self.assertLess(db.calls * 5, db.stmts)
        live = shard.execute("SELECT COUNT(*) AS n FROM chunks")[0]["n"]
        self.assertEqual(live, 51)  # 1 pre-existing + 50, exactly once


class PaginationWatermark(unittest.TestCase):
    def test_merged_oldest_first_no_watermark_skip(self):
        # 150 issues hourly from t=0, 150 comments hourly from t=30m:
        # one-page fetching capped at 200 and jumped the watermark
        # past untaken issues. Oracle: taken set is exactly the 200
        # oldest merged, watermark == last taken updated_at.
        def ts(minutes):
            return f"2027-01-02T{minutes // 60:02d}:{minutes % 60:02d}:00Z"

        issues = [
            {
                "number": i,
                "title": f"i{i}",
                "body": "b",
                "html_url": "u",
                "created_at": ts(0),
                "updated_at": ts(i * 60),
            }
            for i in range(150)
        ]
        comments = [
            {
                "id": i,
                "body": "c",
                "html_url": "u",
                "issue_url": "https://api.github.com/x/issues/1",
                "user": {"login": "x"},
                "created_at": ts(0),
                "updated_at": ts(30 + i * 60),
            }
            for i in range(150)
        ]

        def fake_get(token, url):
            page = int(url.rsplit("page=", 1)[1])
            data = comments if "/comments" in url else issues
            return data[(page - 1) * 100 : page * 100]

        orig = publish.gh_get
        publish.gh_get = fake_get
        try:
            records, watermark = publish.github_records("t", "o/r", ts(0), 200)
        finally:
            publish.gh_get = orig
        self.assertEqual(len(records), 200)
        taken = [r.updated_at for r in records]
        self.assertEqual(taken, sorted(taken))
        self.assertEqual(watermark, taken[-1])
        all_ts = sorted(
            [i["updated_at"] for i in issues] + [c["updated_at"] for c in comments]
        )
        self.assertEqual(taken, all_ts[:200])  # nothing skipped


class CensusWatermark(unittest.TestCase):
    def test_census_reports_watermark_and_tolerates_absent_table(self):
        shard, content, keyword = make_stores()
        # No ingest_watermarks table yet: None, not an exception.
        self.assertIsNone(publish.census(shard, content, keyword)["watermark"])
        publish.set_watermark(shard, "github:o/r", "2027-01-02T12:43:54Z")
        out = publish.census(shard, content, keyword, repo="o/r")
        self.assertEqual(out["watermark"], "2027-01-02T12:43:54Z")
        self.assertEqual(out["shard"], 1)


if __name__ == "__main__":
    unittest.main()
