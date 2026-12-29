// A pull page reads the kept author tops a chunk at a time (#31312).
//
// Oracle: a reference page computed from every stored row, sorted in
// (author, seq) order and cut at the page size, for random frontiers
// across more authors than one chunk holds.

import assert from "node:assert/strict";
import { test } from "node:test";
import { DatabaseSync } from "node:sqlite";
import { AUTHOR_TOPS_CHUNK, BRIDGE_SCHEMA, BridgeStore } from "../src/bridge-store.ts";

function world(authors: number, perAuthor: (i: number) => number) {
  const db = new DatabaseSync(":memory:");
  let topReads = 0;
  const sql = {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        if (/FROM bridge_author_tops/.test(query)) topReads += rows.length;
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  const store = new BridgeStore(sql as never);
  const hex = (n: number) => n.toString(16).padStart(64, "0");
  const rows: { author: string; seq: number; id: string }[] = [];
  const insert = db.prepare("INSERT INTO bridge_events (author, seq, id, bytes) VALUES (?, ?, ?, x'00')");
  for (let i = 0; i < authors; i++) {
    const author = hex(i * 7919 + 11);
    for (let seq = 0; seq < perAuthor(i); seq++) {
      const id = hex(i * 1_000_003 + seq * 31 + 5);
      insert.run(author, seq, id);
      rows.push({ author, seq, id });
    }
  }
  rows.sort((a, b) => (a.author < b.author ? -1 : a.author > b.author ? 1 : a.seq - b.seq));
  return { store, rows, topReads: () => topReads, resetReads: () => (topReads = 0) };
}

function reference(rows: { author: string; seq: number }[], positions: Map<string, number>, max: number) {
  const due = rows.filter((r) => r.seq >= (positions.get(r.author) ?? 0));
  return { keys: due.slice(0, max).map((r) => `${r.author}/${r.seq}`), more: due.length > max };
}

test("pages match the reference across chunk boundaries", () => {
  const { store, rows } = world(AUTHOR_TOPS_CHUNK * 3 + 7, (i) => 1 + (i % 3));
  const authors = [...new Set(rows.map((r) => r.author))];
  let seed = 7;
  const rand = () => {
    seed = (seed * 1_103_515_245 + 12_345) % 2 ** 31;
    return seed / 2 ** 31;
  };
  for (let trial = 0; trial < 40; trial++) {
    const positions = new Map<string, number>();
    const caughtUpTo = Math.floor(rand() * authors.length);
    for (const [i, a] of authors.entries()) {
      if (i < caughtUpTo || rand() < 0.3) positions.set(a, Math.floor(rand() * 4));
    }
    const max = 1 + Math.floor(rand() * 512);
    const page = store.eventsFrom(positions, max);
    const want = reference(rows, positions, max);
    assert.deepEqual(
      page.events.map((e) => `${e.author}/${e.seq}`),
      want.keys,
      `trial ${trial}`,
    );
    assert.equal(page.more, want.more, `trial ${trial} more`);
  }
});

test("a page that fills early reads the tops it reached, not every author", () => {
  const authors = AUTHOR_TOPS_CHUNK * 8;
  const w = world(authors, () => 1);
  w.store.eventsFrom(new Map(), 1); // builds the kept tops
  w.resetReads();
  const page = w.store.eventsFrom(new Map(), 100);
  assert.equal(page.events.length, 100);
  assert.equal(page.more, true);
  assert.ok(w.topReads() <= AUTHOR_TOPS_CHUNK, `read ${w.topReads()} tops for a 100-event page`);
});
