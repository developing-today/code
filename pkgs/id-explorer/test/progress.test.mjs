import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest, pack, unpack } from "../graph/pack.mjs";
import { maxBytes } from "../player/saves.mjs";
import { progressInternal, serveProgress } from "../src/progress.mjs";
import { catalogDb } from "./catalog-db.mjs";

function fixture(t) {
  const storage = catalogDb();
  t.after(() => storage.close());
  const owner = "u-" + "a".repeat(64);
  const store = { idFromName: name => name };
  const state = { storage, id: "player-progress-v1-" + owner };
  async function send(command, status = 200, admit = true) {
    const request = new Request("https://progress.internal" + progressInternal, {
      method: "POST", headers: { "x-progress-owner": owner },
      body: JSON.stringify({ owner, app: "asteroids", version: "0.1.0", ...command }),
    });
    const response = await serveProgress(state, store, request, () => admit);
    const data = await response.json();
    assert.equal(response.status, status, data.error);
    return data;
  }
  return { send, sql: storage.sql };
}

test("progress accepts replay and world snapshots with bounded game metadata", async t => {
  const { send } = fixture(t);
  const position = { state: "move|north|🍀", seed: "0123456789012345", order: [3, 1, 2, 0] };
  const payload = JSON.stringify(position);
  const write = { op: "write", base: null, payload };
  await send({ ...write, app: "unknown" }, 400);
  await send({ ...write, app: "atlas-notes" }, 400);
  await send({ ...write, version: "0.0.0" }, 400);
  await send({ ...write, base: undefined }, 400);
  await send({ op: "clear" }, 400);
  await send({ op: "read", id: "not-a-hash" }, 400);
  await send(write, 429, false);
  await send({ ...write, payload: "{" }, 400);
  for (const change of [
    { state: "" }, { state: "{}" }, { state: {} }, { state: null }, { state: undefined },
    { player: 5 }, { seats: [0, 1] }, { seats: [1, 1] }, { opponent: "other" },
    { seed: 11 }, { seed: "1".repeat(17) }, { seed: "abc" }, { order: [1, 1, 2, 3] },
    { order: [1, 2, 3, 4] }, { owner: "extra" },
  ]) await send({ ...write, payload: JSON.stringify({ ...position, ...change }) }, 400);
  await send({ ...write, payload: JSON.stringify({ state: "é".repeat(maxBytes / 2) }) }, 413);
  assert.deepEqual(await send({ op: "list" }), { head: null, history: [] });
  const { head } = await send(write);
  assert.deepEqual(await send({ op: "read", id: head }), { id: head, payload });
  const territory = JSON.stringify({ state: "replay", player: 8, seats: [1, 8], opponent: "shared" });
  const other = await send({ ...write, app: "territory", payload: territory });
  assert.equal((await send({ op: "read", id: other.head, app: "territory" })).payload, territory);
  assert.equal((await send({ op: "list" })).head, head);
});

test("private progress follows a native graph edge and fails closed on damaged or misplaced data", async t => {
  const { send, sql } = fixture(t);
  const payload = JSON.stringify({ state: "replay" });
  const { head } = await send({ op: "write", base: null, payload });
  const bytes = new Uint8Array(sql.exec("SELECT data FROM checkpoints").toArray()[0].data);
  const graph = unpack(bytes);
  assert.equal(digest(pack(graph)), head);
  const edge = [...graph.objects.values()].find(o => o.kind === "link" && o.relation === "checkpoint");
  const root = graph.objects.get(edge.from), save = graph.objects.get(edge.to);
  const read = file => new TextDecoder().decode(graph.blobs.get(file.hash));
  assert.equal(JSON.parse(read(root)).app, "asteroids");
  assert.equal(read(save), payload);
  assert.ok([...graph.objects.values()].some(o =>
    o.kind === "property" && o.subject === descriptor(edge) && o.key === "savedAt"));

  // A valid graph copied into another app's row cannot cross the app boundary.
  sql.exec("UPDATE checkpoints SET app='checklist'");
  await send({ op: "read", app: "checklist", id: head }, 500);
  bytes[bytes.length - 1] ^= 1;
  sql.exec("UPDATE checkpoints SET app='asteroids', data=?", bytes.buffer);
  await send({ op: "read", id: head }, 500);
  await send({ op: "write", base: null, payload }, 500);
  assert.equal((await send({ op: "list" })).head, head);
  assert.deepEqual(await send({ op: "clear", base: head }), { head: null, history: [] });
});
