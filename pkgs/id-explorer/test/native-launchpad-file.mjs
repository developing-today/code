// Usage: node test/native-launchpad-file.mjs ABSOLUTE_ID_BINARY [--hosted]
// Or: ... ABSOLUTE_ID_BINARY --kept DIRECTORY STORE OWNER BINDING INVENTORY
// Uses local temporary identities by default. --kept reads a prior signed
// transfer in a private fixture. Neither mode makes a public write.
// Default: ID_OWNED_PLAYER. --hosted: GET the pinned public build on Fleet.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { access, mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join, resolve } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { promisify } from "node:util";
import { descriptor, digest, pack } from "../graph/pack.mjs";
import { loadPack } from "../graph/remote.mjs";
import { firstFrame, launch, owned } from "./owned-checklist-fixture.mjs";
import { nativeFileReader } from "../scripts/native-launchpad-file.mjs";

const execute = promisify(execFile);
const [binary, mode, ...kept] = process.argv.slice(2);
assert.ok(isAbsolute(binary));
if (mode === "--kept") {
  assert.equal(kept.length, 5);
  assert.ok(isAbsolute(kept[0]) && isAbsolute(kept[1]));
} else {
  assert.ok((mode === undefined || mode === "--hosted") && !kept.length);
}

const localBuild = "8877b1ef1245e40e58e6f5e22ee1f4b05a44e65e9953e831ee02645088b08028";
const hostedBuild = "751b6c7e5427d026d8efb69cffce489bdcfd200ec106d108290a9a50bd4e22c5";
const sha = data => createHash("sha256").update(data).digest("hex");
async function hostedFile(path, limit) {
  const response = await fetch("https://id-launchpad.developing-today.workers.dev/try/player/" + path,
    { credentials: "omit", redirect: "error", signal: AbortSignal.timeout(20000) });
  assert.equal(response.status, 200);
  const parts = [];
  let size = 0;
  for await (const chunk of response.body) {
    size += chunk.byteLength;
    assert.ok(size <= limit);
    parts.push(chunk);
  }
  return Buffer.concat(parts);
}

const home = await mkdtemp(join(tmpdir(), "iroh-launchpad-"));
try {
  if (mode === "--hosted") {
    const catalog = await hostedFile("catalog.json", 8 << 20);
    const rows = JSON.parse(catalog.toString("utf8")).filter(row => row.id === "checklist");
    assert.equal(rows.length, 1);
    assert.equal(rows[0].wasmSha256, hostedBuild, "review changed hosted build first");
    const data = await hostedFile("apps/checklist-web.wasm", 1 << 20);
    assert.equal(sha(data), hostedBuild);
    const player = join(home, "hosted");
    await mkdir(join(player, "apps"), { recursive: true });
    await writeFile(join(player, "catalog.json"), catalog);
    await writeFile(join(player, "apps/checklist-web.wasm"), data);
    process.env.ID_OWNED_PLAYER = player;
  }
  await exercise();
} finally {
  await rm(home, { recursive: true, force: true });
}

async function exercise() {
  const source = join(process.env.ID_OWNED_PLAYER, "apps/checklist-web.wasm");
  const bytes = new Uint8Array(await readFile(source));
  const build = sha(bytes);
  assert.equal(build, mode === "--hosted" ? hostedBuild : localBuild);
  const fixture = await owned();
  const [catalog, admission] = fixture.resources;
  const rows = module => [
    { ...catalog, status: "ok", id: "catalog" }, { ...admission, status: "ok", id: "admission" },
    { ...fixture.wasm, bytes: module, status: "ok", id: "wasm" },
  ];
  const start = await launch(rows(bytes), fixture.key, firstFrame);
  const actions = [{ op: "restore", text: start.results[2] },
    { op: "input", participant: 1, text: "add m1 Milk" }, { op: "records" },
    { op: "touch", participant: 1, text: "check m1" }, { op: "records" }];
  const playback = await launch(rows(bytes), fixture.key, actions);
  for (const [i, done] of [false, true].entries()) {
    assert.ok(JSON.parse(playback.results[i]).tasks.some(x => x.id === "m1" && x.text === "Milk" && x.done === done));
  }
  async function replay(module) {
    const delivered = rows(module);
    assert.deepEqual((await launch(delivered, fixture.key, firstFrame, start.events)).results, start.results);
    assert.deepEqual((await launch(delivered, fixture.key, actions, playback.events)).results, playback.results);
  }
  const label = "Checklist", name = "apps/checklist", hash = digest(bytes);
  const file = { kind: "file", label, format: "bytes", size: bytes.length, hash, sources: [] };
  const object = descriptor(file);
  const root = digest(pack({ objects: new Map([[object, file]]) }));
  if (mode === "--kept") {
    // Keep owner and inventory independent of the receiver's local store.
    // Derive all file IDs from the separately built and pinned local oracle.
    const [directory, store, owner, binding, inventory] = kept;
    const selected = { owner, name, binding, inventory, object, hash, root };
    const reader = nativeFileReader({ binary, directory, store, maxBytes: bytes.length,
      authorize(candidate) { assert.deepEqual(candidate, selected); return true; } }, selected);
    const received = await loadPack(root, true, reader);
    assert.deepEqual([...received.objects], [[object, file]]);
    assert.deepEqual(received.blobs.get(hash), bytes);
    await replay(received.blobs.get(hash));
    console.log(JSON.stringify({ mode: "kept", build, size: bytes.length, replay: true,
      fuel: playback.metering.fuel }));
    return;
  }
  const directory = who => join(home, who);
  const store = who => join(home, who + "-graph");
  async function run(who, args, signal) {
    const { stdout } = await execute(binary, ["--data-dir", directory(who), ...args],
      { cwd: home, timeout: 29000, signal });
    return stdout.trim();
  }
  const graph = (who, args, signal) => run(who, ["graph", "--store", store(who), ...args], signal);
  const query = async (who, ...args) => JSON.parse(await graph(who, args));

  const owner = await run("source", ["id"]);
  const peer = await run("receiver", ["id"]);
  assert.notEqual(owner, peer);
  const selection = ["--owner", owner, "--name", name];
  assert.equal(await graph("source", ["add", resolve(source), "--label", label]), object);
  const binding = (await query("source", "bind", name, object)).id;
  const inventory = (await query("source", "share", ...selection)).pin;
  const chosen = { owner, name, binding, inventory, object, hash, root };
  let allowed = true;
  const host = { binary, directory: directory("receiver"), store: store("receiver"),
    maxBytes: bytes.length, authorize: () => allowed };
  const read = nativeFileReader(host, chosen);
  const load = (reader = read) => loadPack(root, true, reader);
  await assert.rejects(load(), /native-selection-unavailable/);

  async function transfer(round, pin, content) {
    const ticket = join(home, round + ".json");
    const flags = ["--timeout", "20", "--expect-pin", pin, ...(content ? ["--content"] : [])];
    const stop = new AbortController();
    const offer = graph("source", ["offer", ...selection, "--peer", peer, "--ticket", ticket,
      ...flags], stop.signal);
    offer.catch(() => {}); // Await the result below, including early listener failure.
    try {
      for (let i = 0; i < 160; i++) {
        if (await access(ticket).then(() => true, () => false)) break;
        await wait(50);
      }
      const received = await query("receiver", "fetch", ticket, "--from", owner,
        "--max-bytes", String(bytes.length), ...flags);
      const sent = JSON.parse(await offer);
      assert.equal(sent.peer, peer);
      assert.equal(received.peer, owner);
      assert.equal(received.pin, pin);
      assert.equal(sent.pin, pin);
      assert.equal(received.transferred_bytes, sent.transferred_bytes);
      return received.transferred_bytes;
    } finally {
      stop.abort();
      await Promise.allSettled([offer]);
    }
  }

  assert.equal(await transfer("references", inventory, false), 0);
  await assert.rejects(load(), /native-selection-unavailable/);
  assert.equal(await transfer("cold", inventory, true), bytes.length);
  // Both native processes have exited. Fresh CLI reads must work offline.
  const state = await load();
  assert.deepEqual([...state.objects], [[object, file]]);
  assert.deepEqual(state.blobs.get(hash), bytes);
  assert.equal(digest(pack(state)), root);
  await replay(state.blobs.get(hash));
  await assert.rejects(read("/try/graph/api?room=connections"), /native-selection-unavailable/);
  for (const change of [{ owner: peer }, { binding: object }, { hash: root }, { inventory: root }]) {
    await assert.rejects(load(nativeFileReader(host, { ...chosen, ...change })), /native-selection-unavailable/);
  }
  await assert.rejects(load(nativeFileReader({ ...host, maxBytes: bytes.length - 1 }, chosen)),
    /native-selection-unavailable/);
  allowed = false;
  await assert.rejects(load(), /native-selection-unavailable/);
  allowed = true;
  assert.equal(await transfer("warm", inventory, true), 0);
  assert.deepEqual((await load()).blobs.get(hash), bytes);

  // An unchanged artifact still needs an explicit new choice after rebinding.
  const next = await query("source", "bind", name, object);
  const updated = (await query("source", "share", ...selection)).pin;
  assert.notEqual(updated, inventory);
  assert.equal(await transfer("rebound", updated, true), 0);
  await assert.rejects(load(), /native-selection-unavailable/);
  const selected = nativeFileReader(host, { ...chosen, inventory: updated, binding: next.id });
  const rebound = (await load(selected)).blobs.get(hash);
  assert.deepEqual(rebound, bytes);
  await replay(rebound);
  console.log(JSON.stringify({ mode: mode ?? "owned", replay: "cold and rebound", fuel: playback.metering.fuel }));
  console.log(JSON.stringify({ build, root, coldBytes: bytes.length, warmBytes: 0, reboundBytes: 0 }));
}
