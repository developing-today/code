// #27758 step 2: a new owner's Private Saves spread over SAVE_SHARDS Durable
// Objects, while an owner with saves from before sharding stays in one object.
// Oracle: an in-memory model of the owner's names, checked against list pages,
// quotas and reads served by separate objects.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { SAVE_SHARDS, routeSaves, saveInternal, savePath, saveShard, serveSaves } from "../src/save-objects.mjs";
import { catalogDb } from "./catalog-db.mjs";

const origin = "https://id.test";
const utf8 = new TextEncoder();
const sha256 = bytes => createHash("sha256").update(bytes).digest("hex");
const encoded = command => encodeURIComponent(JSON.stringify(command));

function r2() {
  const objects = new Map();
  return {
    objects,
    async head(k) { const o = objects.get(k); return o ? { key: k, size: o.size, checksums: o.checksums } : null; },
    async put(k, data) {
      const bytes = data instanceof Uint8Array ? new Uint8Array(data)
        : data == null ? new Uint8Array(0) : new Uint8Array(await new Response(data).arrayBuffer());
      const checksums = { sha256: createHash("sha256").update(bytes).digest().buffer };
      objects.set(k, { bytes, size: bytes.byteLength, checksums });
      return { key: k, size: bytes.byteLength, checksums };
    },
    async get(k, o) {
      const entry = objects.get(k);
      if (!entry) return null;
      const full = entry.bytes;
      const slice = o?.range ? full.subarray(o.range.offset, o.range.offset + o.range.length) : full;
      return { size: full.byteLength, body: new Response(slice).body, arrayBuffer: async () => slice.slice().buffer, checksums: entry.checksums };
    },
    async delete(k) { for (const key of [].concat(k)) objects.delete(key); },
  };
}

// Every object name gets its own SQLite database, as separate Durable Objects do.
function cluster(t) {
  const objects = new Map();
  const bucket = r2();
  const store = {
    idFromName: name => name,
    get(id) {
      let state = objects.get(id);
      if (!state) {
        const storage = catalogDb();
        t.after(() => storage.close());
        let marker, alarm;
        Object.assign(storage, {
          put: async (_k, v) => { marker = v; }, get: async () => marker,
          getAlarm: async () => alarm, setAlarm: async at => { alarm = at; }, deleteAlarm: async () => { alarm = null; },
        });
        state = { id: { toString: () => id }, storage };
        objects.set(id, state);
      }
      return { fetch: (url, init) => serveSaves(state, store, new Request(url, { ...init, duplex: "half" }), bucket) };
    },
  };
  return { store, objects };
}

function client(store, id) {
  return async (fields, body, method = "POST") => {
    const size = body?.byteLength ?? 0;
    const headers = { origin, "x-id-save": encoded({ owner: id, kind: "app", ...fields }) };
    if (method === "POST") Object.assign(headers, { "content-type": "application/octet-stream", "content-length": String(size) });
    else headers["sec-fetch-site"] = "same-origin";
    const res = await routeSaves(new Request(origin + savePath, { method, body: size ? body : undefined, headers }), store, { id, guest: false });
    const value = fields.op === "read" && res.ok ? new Uint8Array(await res.arrayBuffer()) : await res.json();
    return { status: res.status, value };
  };
}

const owner = c => "u-" + c.repeat(64);
const rowsIn = state => state.storage.sql.exec("SELECT count(*) n FROM save_heads").toArray()[0].n;

test("a new owner's saves spread across shards and read back as one ordered set", async t => {
  const { store, objects } = cluster(t);
  const id = owner("d");
  const send = client(store, id);
  // Names include astral characters, which JavaScript and SQLite order differently by UTF-16.
  const names = Array.from({ length: 450 }, (_, i) => (i % 7 === 0 ? "😀/" : i % 5 === 0 ? "\uffef/" : "space/") + i);
  const model = new Map();
  for (const name of names) {
    const body = utf8.encode("save " + name);
    const { status, value } = await send({ op: "write", name, base: null }, body);
    assert.equal(status, 200, JSON.stringify(value));
    model.set(name, { rev: value.item.rev, body });
  }
  const used = [...objects.entries()].filter(([, s]) => rowsIn(s) > 0);
  assert.ok(used.length > SAVE_SHARDS / 2, `expected many shards, got ${used.length}`);
  for (const [objectId, state] of used) {
    const shard = objectId.includes(":") ? Number(objectId.split(":").pop()) : 0;
    for (const { name } of state.storage.sql.exec("SELECT name FROM save_heads").toArray()) {
      assert.equal(saveShard("app", name), shard, `${name} is in the wrong object`);
    }
  }

  const sorted = [...model.keys()].sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
  const seen = [];
  let cursor = null, pages = 0;
  do {
    const { status, value } = await send({ op: "list", ...(cursor === null ? {} : { cursor }) }, undefined, "GET");
    assert.equal(status, 200);
    assert.ok(value.items.length <= 200);
    seen.push(...value.items.map(item => item.name));
    cursor = value.cursor;
    assert.ok(++pages < 10);
  } while (cursor !== null);
  assert.deepEqual(seen, sorted);

  const timed = await send({ op: "list", includeServerTime: true }, undefined, "GET");
  assert.ok(Number.isSafeInteger(timed.value.serverTime));

  const { value: { quota } } = await send({ op: "quota" }, undefined, "GET");
  assert.equal(quota.names, names.length);
  assert.equal(quota.shards, SAVE_SHARDS);
  assert.equal(quota.maxNames, 65536 * SAVE_SHARDS);
  assert.equal(quota.bytes, [...objects.values()].reduce((n, s) =>
    n + s.storage.sql.exec("SELECT bytes FROM save_usage WHERE slot=1").toArray()[0].bytes, 0));

  for (const name of [names[0], names[7], names[10], names[449]]) {
    const { rev, body } = model.get(name);
    assert.deepEqual((await send({ op: "read", name, rev })).value, body);
  }
  const victim = names[3];
  const removed = await send({ op: "remove", name: victim, base: model.get(victim).rev });
  assert.equal(removed.status, 200);
  assert.equal((await send({ op: "quota" }, undefined, "GET")).value.quota.tombstones, 1);
  const compacted = await send({ op: "compact", graceMs: 0 });
  assert.equal(compacted.status, 200);
  assert.equal(compacted.value.reclaimedNames, 0, "a fresh tombstone stays through the replay grace period");
  assert.equal(compacted.value.quota.tombstones, 1);
});

test("a chunked upload stays on the object that holds its name", async t => {
  const { store, objects } = cluster(t);
  const id = owner("e");
  const send = client(store, id);
  const name = "worlds/large";
  const part = new Uint8Array(1024).fill(7);
  const init = await send({ op: "upload_init", name, base: null, totalSize: 3072, chunkBytes: 1024, hash: sha256(new Uint8Array(3072).fill(7)) });
  assert.equal(init.status, 200, JSON.stringify(init.value));
  const shard = saveShard("app", name);
  assert.equal(Number.parseInt(init.value.uploadId.slice(0, 2), 16), shard);
  for (let idx = 0; idx < 3; idx++) {
    assert.equal((await send({ op: "upload_part", uploadId: init.value.uploadId, idx }, part)).status, 200);
  }
  assert.equal((await send({ op: "upload_status", uploadId: init.value.uploadId }, undefined, "GET")).value.uploadedBytes, 3072);
  const done = await send({ op: "upload_commit", uploadId: init.value.uploadId, name, base: null });
  assert.equal(done.status, 200, JSON.stringify(done.value));
  const home = objects.get("private-saves-v1-" + id + (shard ? ":" + shard : ""));
  assert.equal(rowsIn(home), 1);
  assert.deepEqual((await send({ op: "read", name, rev: done.value.item.rev })).value, new Uint8Array(3072).fill(7));
  // An upload ID that names another shard finds nothing there.
  const other = ((shard + 1) % SAVE_SHARDS).toString(16).padStart(2, "0") + init.value.uploadId.slice(2);
  assert.equal((await send({ op: "upload_status", uploadId: other }, undefined, "GET")).status, 404);
});

test("owners with saves from before sharding stay in one object, and an older worker cannot write to a sharded owner", async t => {
  const { store, objects } = cluster(t);
  const internal = (id, fields, extra = {}) => store.get("private-saves-v1-" + id).fetch("https://saves.internal" + saveInternal, {
    method: "POST",
    headers: { "x-private-owner": id, "x-private-length": "0", "x-id-save": encoded({ owner: id, kind: "app", ...fields }), ...extra },
  });

  // A worker that predates sharding sends no shard number and pins the owner to one object.
  const legacy = owner("f");
  assert.equal((await internal(legacy, { op: "list" })).status, 200);
  const send = client(store, legacy);
  for (let i = 0; i < 40; i++) assert.equal((await send({ op: "write", name: "old/" + i, base: null }, utf8.encode("x"))).status, 200);
  assert.equal(objects.size, 1, "a legacy owner never reaches another object");
  assert.equal(rowsIn(objects.get("private-saves-v1-" + legacy)), 40);
  assert.equal((await send({ op: "quota" }, undefined, "GET")).value.quota.maxNames, 65536);

  // A current worker places a fresh owner across shards; an older worker is then refused.
  const fresh = owner("9");
  assert.equal((await client(store, fresh)({ op: "list" }, undefined, "GET")).status, 200);
  assert.equal((await internal(fresh, { op: "list" })).status, 503);
  // A request sent to the wrong shard is refused rather than stored there.
  const name = Array.from({ length: 64 }, (_, i) => "n" + i).find(n => saveShard("app", n) !== 0);
  assert.equal((await internal(fresh, { op: "write", name, base: null }, { "x-private-shard": "0" })).status, 400);
  for (const bad of ["16", "-1", "01", "x"]) {
    assert.equal((await internal(fresh, { op: "list" }, { "x-private-shard": bad })).status, 404);
  }
});
