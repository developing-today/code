// Named authors' heads are read by key (#30246).
//
// Oracle: the answer is what one scan of every chain gives for the
// same list, duplicates and unknown authors included; a short list
// never scans every chain.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore, HEADS_BY_KEY_MAX } from "../src/bridge-store.ts";

function store(chains: number) {
  const db = new DatabaseSync(":memory:");
  const queries: string[] = [];
  const sql = {
    exec(query: string, ...params: unknown[]) {
      queries.push(query);
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  const insert = db.prepare("INSERT INTO bridge_chains (author, next_seq, head, frozen) VALUES (?, ?, ?, 0)");
  const authors: string[] = [];
  for (let i = 0; i < chains; i++) {
    const author = i.toString(16).padStart(64, "0");
    authors.push(author);
    insert.run(author, (i % 5) + 1, (i % 251).toString(16).padStart(64, "0"));
  }
  const scan = new Map(
    (db.prepare("SELECT author, next_seq, head FROM bridge_chains").all() as Record<string, unknown>[]).map((r) => [
      String(r.author),
      { next_seq: Number(r.next_seq), head: String(r.head) },
    ]),
  );
  const want = (list: string[]) =>
    list.map((author) => ({ author, next_seq: scan.get(author)?.next_seq ?? 0, head: scan.get(author)?.head ?? null }));
  return { authors, queries, store: new BridgeStore(sql as never), want };
}

const scansEveryChain = (q: string) => /FROM bridge_chains\s*$/.test(q.trim());

test("a few named authors are read by key, as a scan would answer", () => {
  const { authors, queries, store: s, want } = store(3000);
  const list = [authors[7]!, "ff".repeat(32), authors[2999]!, authors[7]!, authors[0]!];
  queries.length = 0;
  assert.deepEqual(s.heads(list), want(list));
  assert.equal(queries.filter(scansEveryChain).length, 0);
  assert.equal(queries.length, 4, "one keyed read per distinct author");
  assert.deepEqual(s.heads([]), []);
});

test("a list longer than the keyed limit scans once, with the same answer", () => {
  const { authors, queries, store: s, want } = store(HEADS_BY_KEY_MAX + 10);
  const list = authors.slice(0, HEADS_BY_KEY_MAX + 1);
  queries.length = 0;
  assert.deepEqual(s.heads(list), want(list));
  assert.equal(queries.filter(scansEveryChain).length, 1);
  const short = authors.slice(100, 100 + HEADS_BY_KEY_MAX);
  queries.length = 0;
  assert.deepEqual(s.heads(short), want(short));
  assert.equal(queries.filter(scansEveryChain).length, 0);
  // Every author, unnamed: the scan, as before.
  assert.equal(s.heads().length, HEADS_BY_KEY_MAX + 10);
});
