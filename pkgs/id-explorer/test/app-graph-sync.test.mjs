import assert from "node:assert/strict";
import test from "node:test";
import {
  AppGraphMirror,
  CONFLICT_PREDICATE,
  formatAppGraphRecords,
  isFlagshipGraphApp,
  parseAppGraphRecords,
  reconcileAppSnapshots,
} from "../player/graph-sync.mjs";

function memoryStorage() {
  const data = new Map();
  return {
    get length() { return data.size; },
    key(i) { return [...data.keys()][i] ?? null; },
    getItem(k) { return data.get(k) ?? null; },
    setItem(k, v) { data.set(k, String(v)); },
    removeItem(k) { data.delete(k); },
  };
}

test("parseAppGraphRecords parses all 4 flagship namespaces and rejects cross-namespace injection", () => {
  const samples = [
    ["checklist", 'id.checklist/v1:todo:item:m1\ttype\t"checklist_item"\nid.checklist/v1:todo:item:m1\tdone\ttrue'],
    ["obsidian", 'id.obsidian/v1:note:alpha\tlinks_to\t"beta"\nid.obsidian/v1:note:alpha\ttype\t"note"'],
    ["notebook", 'id.notebook/v1:cell:c1\tdepends_on\t"c0"\nid.notebook/v1:cell:c1\tsource\t"x = 1"'],
    ["bookmarks", 'id.bookmarks/v1:mark:1\ttagged\t"rust"\nid.bookmarks/v1:mark:1\turl\t"https://example.org/"'],
  ];
  for (const [appId, raw] of samples) {
    assert.equal(isFlagshipGraphApp(appId), true);
    const parsed = parseAppGraphRecords(appId, raw);
    assert.equal(parsed.length, 2);
    const roundTrip = formatAppGraphRecords(parsed);
    assert.deepEqual(parseAppGraphRecords(appId, roundTrip), parsed);
  }
  assert.deepEqual(parseAppGraphRecords("checklist", "GRAPH_EXPORT empty"), []);
  assert.equal(isFlagshipGraphApp("unknown-app"), false);
  assert.throws(() => parseAppGraphRecords("checklist", 'id.obsidian/v1:note:x\ttype\t"note"'), /prefix/);
  assert.throws(() => parseAppGraphRecords("obsidian", "id.obsidian/v1:note:x\ttype\t{bad"), /JSON/);
  assert.throws(() => parseAppGraphRecords("notebook", "id.notebook/v1:cell:c1\tonly-two"), /3 tab/);
  assert.throws(() => parseAppGraphRecords("bookmarks", 'id.bookmarks/v1:mark:1\ttype\t"a\u0007b"'), /control/);
});

test("Oracle: reconcileAppSnapshots unions multi-value edges and is commutative/idempotent across 120 seeded pairs", () => {
  // Deterministic LCG PRNG for reproducible property check.
  let seed = 0x1337c0de;
  const next = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed;
  };
  const apps = ["checklist", "obsidian", "notebook", "bookmarks"];
  const prefix = {
    checklist: "id.checklist/v1:list:i",
    obsidian: "id.obsidian/v1:note:n",
    notebook: "id.notebook/v1:cell:c",
    bookmarks: "id.bookmarks/v1:mark:m",
  };
  const scalars = ["text", "title", "note", "source"];
  const multis = ["links_to", "depends_on", "tagged"];

  for (let i = 0; i < 120; i++) {
    const app = apps[i % apps.length];
    const p = prefix[app];
    const mk = (replicaId) => {
      const triples = [];
      const count = 1 + (next() % 4);
      for (let j = 0; j < count; j++) {
        const subj = `${p}${next() % 3}`;
        if ((next() & 1) === 0) {
          triples.push({
            subject: subj,
            predicate: scalars[next() % scalars.length],
            objectJson: JSON.stringify(`val-${next() % 5}`),
          });
        } else {
          triples.push({
            subject: subj,
            predicate: multis[next() % multis.length],
            objectJson: JSON.stringify(`edge-${next() % 5}`),
          });
        }
      }
      return { replicaId, logicalClock: next() % 4, triples };
    };
    const a = mk("alice");
    const b = mk("bob");

    const ab = reconcileAppSnapshots(app, a, b);
    const ba = reconcileAppSnapshots(app, b, a);
    assert.deepEqual(ab, ba, `commutativity violated on iteration ${i}`);

    const aa = reconcileAppSnapshots(app, a, a);
    assert.equal(aa.conflicts.length, 0, `idempotence conflict on iteration ${i}`);
  }

  // Explicit multi-value union check (no false conflict).
  const resMulti = reconcileAppSnapshots(
    "obsidian",
    { replicaId: "a", logicalClock: 1, triples: [{ subject: "id.obsidian/v1:note:n1", predicate: "links_to", objectJson: '"beta"' }] },
    { replicaId: "b", logicalClock: 1, triples: [{ subject: "id.obsidian/v1:note:n1", predicate: "links_to", objectJson: '"gamma"' }] },
  );
  assert.equal(resMulti.conflicts.length, 0);
  assert.equal(resMulti.triples.length, 2);

  // Explicit scalar conflict marker triple emission.
  const resConflict = reconcileAppSnapshots(
    "checklist",
    { replicaId: "alice", logicalClock: 2, triples: [{ subject: "id.checklist/v1:todo:item:1", predicate: "text", objectJson: '"Milk"' }] },
    { replicaId: "bob", logicalClock: 2, triples: [{ subject: "id.checklist/v1:todo:item:1", predicate: "text", objectJson: '"Oat milk"' }] },
  );
  assert.equal(resConflict.conflicts.length, 1);
  assert.equal(resConflict.conflicts[0].winningValue, '"Oat milk"');
  assert.ok(resConflict.triples.some((t) => t.predicate === CONFLICT_PREDICATE));
});

test("AppGraphMirror persists snapshots, notifies subscribers, and merges remote edits", () => {
  const storage = memoryStorage();
  const seen = [];
  const mirror = new AppGraphMirror("checklist", "u-test", { replicaId: "tab-a", storage });
  const unsub = mirror.subscribe((snap) => seen.push(snap));

  mirror.record('id.checklist/v1:todo:item:t1\ttext\t"Buy tea"');
  assert.equal(seen.length, 1);
  assert.equal(mirror.snapshot.logicalClock, 1);

  const merged = mirror.mergeRemote({
    replicaId: "tab-b",
    logicalClock: 3,
    triples: [{ subject: "id.checklist/v1:todo:item:t1", predicate: "text", objectJson: '"Buy green tea"' }],
  });
  assert.equal(merged.conflicts.length, 1);
  assert.equal(seen.length, 2);
  assert.ok(mirror.exportText().includes(CONFLICT_PREDICATE));

  const reloaded = new AppGraphMirror("checklist", "u-test", { replicaId: "tab-c", storage });
  assert.equal(reloaded.snapshot.logicalClock, 3);
  assert.equal(reloaded.snapshot.conflicts.length, 1);

  unsub();
  mirror.close();
  reloaded.close();
});
