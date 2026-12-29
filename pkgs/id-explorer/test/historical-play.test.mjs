import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { readFile } from "node:fs/promises";
import { createPageSession } from "../player/graph-page-session.mjs";
import { graphPageSnapshot } from "../player/graph-pages.mjs";
import {
  RunSession, exportRunJson, reimportRunBundle, verifyRunTranscript,
} from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { parseTickIntervals, WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { createGraphReader } from "../player/graph-read.mjs";
import { historicalPlayer } from "../src/historical-play.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const encode = text => new TextEncoder().encode(text);
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const name = "u-" + "d".repeat(64) + "/art/hat";
const ask = { cap: "graph.get", id: "art", args: { name } };
function reply(data, version = "1") {
  const bytes = encode(data);
  return { name, version, via: "newest", ref: digest(bytes), encoding: "utf8", data, size: bytes.length };
}

const catalogEntry = bytes => {
  const buildSha256 = sha(bytes);
  return { module: new WebAssembly.Module(bytes), evidence: { appId: "wardrobe", appVersion: "1",
    abi: "id.roc-web-wasm/v1", revision: "a".repeat(40), releaseSha256: sha("fixture release"),
    validatorSha256: buildSha256, buildSha256 } };
};

async function recorded({ request = ask, missing, answer = reply("red") } = {}) {
  const wasm = buildSyntheticRocWasmBytes({}, {
    wants: JSON.stringify({ requests: [request] }), afterUpdateWants: '{"subscribe":["time.tick:50"]}',
  });
  const entry = catalogEntry(wasm);
  const { appId, appVersion, buildSha256 } = entry.evidence;
  const session = new RunSession({ appId, appVersion, buildSha256, seed: 7n, runId: "old", startedAt: 17,
    clock: () => 17, guest: await WebWasmApp.fromModule(entry.module, 7n, { buildSha256 }) });
  session.start();
  const [call] = session.issueEffects(() => true);
  if (missing) call.reject({ error: missing });
  else call.resolve(answer);
  session.input("wear red");
  session.end();
  const bundle = session.exportBundle(), text = exportRunJson(bundle);
  const archive = [catalogEntry(buildSyntheticRocWasmBytes()), entry];
  return { entry, bundle, text, host: { archive, local: () => "active", allow: () => true } };
}

// The second oracle uses the native recorder and verifier directly, outside
// the historical player. Both the effect and the user's new action change
// the guest accumulator; the observable view and the end hash bind them.
test("exact and recorded-stub play use only the older module and the archived reply, with no network", async t => {
  const { entry, bundle, text, host } = await recorded();
  t.mock.method(globalThis, "fetch", () => { throw Error("unexpected network"); });
  const fail = () => assert.fail("no adapter or current lookup");
  const player = historicalPlayer({ ...host, adapter: { id: "old/v1", read: fail },
    current: { id: "now/v2", read: fail } });
  const exact = await player.exact(text);
  assert.equal(exact.status, "exact", exact.reason);
  assert.equal(exact.finalStateHash, bundle.frames.at(-1).stateHash);
  const run = await player.play(text, 9n);
  const screen = await run.input("try another hat");
  await run.tick(50);
  assert.notEqual(screen.viewText, run.initial.viewText);
  const { transcript, decisions, publishable } = await run.end();
  assert.equal(publishable, false);
  await assert.rejects(run.end(), /inactive/);
  const { bundle: fresh } = reimportRunBundle(transcript);
  assert.notEqual(fresh.header.runId, "old");
  assert.equal(fresh.header.buildSha256, entry.evidence.buildSha256);
  assert.deepEqual(fresh.header.consent, { privateArchive: false, publicGraph: false, replicate: false });
  assert.deepEqual(fresh.frames[0].payload.historical.source, { runId: "old", sha256: JSON.parse(text).sha256 });
  assert.equal(decisions.length, 1);
  assert.deepEqual(decisions, [{ source: "recorded", reason: null, completion: 3,
    at: fresh.frames[2].nowMs, seq: 3, id: "art", ref: reply("red").ref }]);
  assert.deepEqual(fresh.frames[2].payload.event, bundle.frames[2].payload.event);
  assert.deepEqual(fresh.frames[2].payload.provenance, decisions[0]);
  const oracle = await verifyRunTranscript(fresh, { requireEffects: true, parseTickIntervals,
    createGuest: seed => WebWasmApp.fromModule(entry.module, seed, entry.evidence) });
  assert.ok(oracle.verified, oracle.error);
  assert.notEqual(oracle.finalStateHash, exact.finalStateHash);
  assert.equal(exportRunJson(bundle), text);
  assert.equal(fetch.mock.callCount(), 0);
});

for (const source of ["compatible", "current"]) {
  test("unavailable original read uses " + source + " only in a fresh private run and replays offline", async () => {
    const { text, host } = await recorded({ missing: "unavailable" });
    const calls = [];
    const reader = tier => ({ id: tier + "/v2", async read(args, release) {
      assert.deepEqual(args, ask.args);
      assert.deepEqual(release, host.archive[1].evidence);
      calls.push(tier);
      if (tier !== source) return null;
      return { answer: reply("blue", "2"), binding: digest(encode("verified binding for blue")) };
    } });
    const player = historicalPlayer({ ...host, adapter: reader("compatible"), current: reader("current") });
    assert.equal((await player.exact(text)).status, "exact");
    assert.deepEqual(calls, []);
    const run = await player.play(text);
    const { transcript, decisions: [decision] } = await run.end();
    assert.deepEqual(calls, source === "current" ? ["compatible", "current"] : ["compatible"]);
    assert.equal(decision.source, source);
    assert.deepEqual(run.initial.decisions, [decision]);
    assert.equal(decision.reason, "unavailable");
    assert.equal(decision.reader, source + "/v2");
    assert.equal(decision.binding, digest(encode("verified binding for blue")));
    if (source === "current") assert.equal(decision.compatible, "unavailable");
    const { bundle } = reimportRunBundle(transcript);
    assert.deepEqual(bundle.frames[2].payload.event.value, reply("blue", "2"));
    assert.deepEqual(bundle.frames[2].payload.provenance, decision);
    assert.equal((await historicalPlayer(host).exact(transcript)).status, "exact");
    if (source === "current") delete bundle.frames[2].payload.provenance.compatible;
    else delete bundle.frames[2].payload.provenance;
    assert.equal((await player.exact(exportRunJson({ header: bundle.header, frames: bundle.frames }))).reason,
      "missing-provenance");
    assert.deepEqual(JSON.parse(text).frames[2].payload.event.value, { error: "unavailable" });
  });
}

test("missing evidence, an unapproved module or a withheld answer cannot silently fall back", async () => {
  const { host, text, bundle } = await recorded();
  const reader = { id: "forbidden/v1", read: () => assert.fail("no fallback") };
  const player = historicalPlayer({ ...host, adapter: reader, current: reader });
  assert.equal((await historicalPlayer({ ...host, archive: [host.archive[0]] }).exact(text)).reason, "missing-release");
  const { header, frames } = bundle;
  const incomplete = exportRunJson({ header, frames: [...frames.slice(0, 2), { ...frames.at(-1), seq: 3 }] });
  assert.equal((await player.exact(incomplete)).reason, "missing-answer");
  await assert.rejects(player.play(incomplete), /missing-answer/);
  for (const sample of [
    { missing: "denied" }, { answer: { ...reply("red"), data: "bad" } },
    { answer: { ...reply("red"), name: name + "s" } },
    { request: { ...ask, cap: "graph.put" } },
    { request: { ...ask, args: { name, version: "2" } } },
  ]) {
    const f = await recorded(sample);
    const denied = historicalPlayer({ ...f.host, adapter: reader, current: reader });
    assert.equal((await denied.exact(f.text)).status, "incomplete");
    await assert.rejects(denied.play(f.text));
  }
});

test("immutable refs cannot be substituted and malformed adapters do not enable live reads", async () => {
  const { host, text } = await recorded({ request: { ...ask, args: { ref: digest(encode("old")) } },
    missing: "not_found" });
  let queries = 0;
  const current = { id: "current/v1", read() { queries++; } };
  const bytes = encode("different");
  const answer = { ref: digest(bytes), encoding: "utf8", data: "different", size: bytes.length };
  const adapter = { id: "compat/v1", read: () => ({ answer, binding: answer.ref }) };
  await assert.rejects(historicalPlayer({ ...host, adapter, current }).play(text), /changed-content/);
  await assert.rejects(historicalPlayer({ ...host, current, allow: ({ reader }) => reader === "current/v2" })
    .play(text), /read-denied/);
  await assert.rejects(historicalPlayer({ ...host, current, adapter: { ...adapter, id: "unversioned" } })
    .play(text), /unversioned-reader/);
  assert.equal(queries, 0);
});

test("local retraction stays private, quarantine blocks execution and revocation during a read stops delivery", async () => {
  const { host, text } = await recorded();
  const player = historicalPlayer({ ...host, local: ({ read }) => read ? "local-retracted" : "active" });
  assert.equal((await player.exact(text)).retracted, true);
  const run = await player.play(text);
  const result = await run.end();
  assert.ok(result.retracted && !result.publishable);
  const blocked = historicalPlayer({ ...host, local: () => "quarantined" });
  assert.deepEqual(await blocked.exact(text), { status: "inspection-only", reason: "quarantined", publishable: false });
  await assert.rejects(blocked.play(text), /quarantined/);
  const f = await recorded({ missing: "not_found" });
  let allowed = true;
  const current = { id: "live/v1", async read() {
    allowed = false;
    return { answer: reply("red"), binding: digest(encode("binding")) };
  } };
  await assert.rejects(historicalPlayer({ ...f.host, current, allow: () => allowed }).play(f.text), /read-denied/);
  assert.equal(allowed, false);
});

test("late local retraction labels the returned bytes and rechecks their exact digest", async () => {
  const { host, text, bundle } = await recorded();
  for (const trigger of ["export", "source"]) {
    const inspected = new Set();
    const player = historicalPlayer({ ...host, local({ source }) {
      if (source.runId === "old")
        return trigger === "source" && inspected.size ? "local-retracted" : "active";
      inspected.add(source.sha256);
      return trigger === "export" && inspected.size === 1 ? "local-retracted" : "active";
    } });
    const run = await player.play(text);
    assert.equal(run.initial.retracted, false);
    const result = await run.end();
    assert.equal(result.retracted, true);
    assert.equal(result.publishable, false);
    const { bundle: fresh, sha256 } = reimportRunBundle(result.transcript);
    assert.equal(inspected.size, 2);
    assert.ok(inspected.has(sha256));
    assert.equal(fresh.frames[0].payload.historical.retracted, true);
    assert.equal(fresh.header.consent.publicGraph, false);
    assert.equal(fresh.header.consent.replicate, false);
    const proof = await historicalPlayer(host).exact(result.transcript);
    assert.equal(proof.status, "exact");
    assert.equal(proof.retracted, true);
    assert.equal(exportRunJson(bundle), text);
  }
});

test("a corrected export still needs approval and cannot keep a live fallback", async () => {
  const { host, text } = await recorded();
  const inspected = new Set();
  const player = historicalPlayer({ ...host, local({ source }) {
    if (source.runId === "old") return "active";
    inspected.add(source.sha256);
    return inspected.size === 1 ? "local-retracted" : "quarantined";
  } });
  const run = await player.play(text);
  await assert.rejects(run.end(), /quarantined/);
  assert.equal(inspected.size, 2);

  const missing = await recorded({ missing: "not_found" });
  let reads = 0;
  const live = historicalPlayer({ ...missing.host,
    local: ({ source }) => source.runId === "old" ? "active" : "local-retracted",
    current: { id: "live/v1", read() {
      reads++;
      return { answer: reply("red"), binding: digest(encode("binding")) };
    } },
  });
  const fresh = await live.play(missing.text);
  await assert.rejects(fresh.end(), /read-denied/);
  assert.equal(reads, 1);
});

test("release and dependency authorization survive neither a changed grant nor a changed digest", async () => {
  const { text, host } = await recorded();
  let allowed = true;
  const player = historicalPlayer({ ...host, allow: () => allowed });
  const fresh = await player.play(text);
  allowed = false;
  await assert.rejects(fresh.end(), /read-denied/);
  const pinned = JSON.parse(text).sha256;
  const onlyOriginal = historicalPlayer({ ...host, local: ({ source }) => source.sha256 === pinned && "active" });
  assert.equal((await onlyOriginal.exact(text)).status, "exact");
  const { bundle: { header, frames } } = reimportRunBundle(text);
  header.runId = "cloned";
  assert.equal((await onlyOriginal.exact(exportRunJson({ header, frames }))).reason, "withheld");
});

test("for every eligible tier, the first available answer wins and denial never tries another tier", async () => {
  const old = await recorded(), unavailable = await recorded({ missing: "not_found" });
  for (const stub of [true, false]) for (const substitute of [true, false]) {
    for (const allowed of [true, false]) {
      const { host, text } = stub ? old : unavailable;
      const calls = [];
      const reader = tier => ({ id: tier + "/v1", read() {
        calls.push(tier);
        if (tier === "adapter" && !substitute) return null;
        return { answer: reply(tier), binding: digest(encode(tier)) };
      } });
      const player = historicalPlayer({ ...host, adapter: reader("adapter"), current: reader("current"),
        allow: ({ source, tier }) => {
          assert.equal(source.runId, "old");
          assert.ok(["recorded", "compatible", "current"].includes(tier));
          return allowed;
        } });
      if (!allowed) {
        await assert.rejects(player.play(text), /read-denied/);
        assert.deepEqual(calls, []);
        continue;
      }
      const run = await player.play(text);
      const { decisions, transcript } = await run.end();
      assert.equal(decisions[0].source, stub ? "recorded" : substitute ? "compatible" : "current");
      assert.deepEqual(calls, stub ? [] : substitute ? ["adapter"] : ["adapter", "current"]);
      assert.equal((await historicalPlayer(host).exact(transcript)).status, "exact");
    }
  }
});

test("file-object replies require the held descriptor, exact bytes and size, and separate local permission", async () => {
  const bytes = encode("blue hat");
  const file = { kind: "file", format: "text", size: bytes.length, label: "hat", hash: digest(bytes), sources: [] };
  const ref = descriptor(file);
  const request = { ...ask, args: { ref } };
  const objects = new Map([[ref, { file }], [file.hash, bytes]]);
  const read = createGraphReader({ digest, descriptor, objects, upstreams: [] });
  const answer = await read(request.args);
  assert.equal(answer.ref, file.hash);
  assert.notEqual(answer.ref, ref);
  const { host, text } = await recorded({ request, answer });
  const pinned = historicalPlayer({ ...host, descriptors: [file], local: ({ read }) =>
    (!read || (read.request.args.ref === ref && read.answer.ref === file.hash)) && "active" });
  assert.equal((await pinned.exact(text)).status, "exact");
  const play = await pinned.play(text);
  const { transcript, decisions } = await play.end();
  assert.equal((await pinned.exact(transcript)).status, "exact");
  assert.equal(decisions[0].ref, file.hash);
  assert.equal((await historicalPlayer(host).exact(text)).reason, "changed-content");
  const withheld = historicalPlayer({ ...host, descriptors: [file],
    local: ({ read }) => read?.request.args.ref === ref ? "quarantined" : "active" });
  assert.equal((await withheld.exact(text)).status, "inspection-only");
  for (const changed of [{ ...file, hash: digest(encode("forged")) }, { ...file, size: file.size + 1 }]) {
    const bad = await recorded({ request: { ...ask, args: { ref: descriptor(changed) } }, answer });
    const player = historicalPlayer({ ...bad.host, descriptors: [changed] });
    assert.equal((await player.exact(bad.text)).reason, "changed-content");
    await assert.rejects(player.play(bad.text), /changed-content/);
  }

  const description = JSON.stringify({ format: "text", hash: file.hash, kind: "file", label: "hat",
    size: file.size, sources: [] });
  assert.equal(digest(encode(description)), ref);
  const echoed = await recorded({ request,
    answer: { ref, data: description, encoding: "utf8", size: encode(description).length } });
  assert.equal((await pinned.exact(echoed.text)).reason, "changed-content");

  const missing = await recorded({ request, missing: "not_found" });
  const adapt = binding => historicalPlayer({ ...missing.host, descriptors: [file],
    adapter: { id: "stored/v1", read: () => ({ answer, binding }) } });
  await assert.rejects(adapt(file.hash).play(missing.text), /missing-binding/);
  const run = await adapt(ref).play(missing.text);
  const result = await run.end();
  assert.equal(result.decisions[0].binding, ref);
  assert.equal(result.decisions[0].ref, file.hash);
  assert.equal((await pinned.exact(result.transcript)).status, "exact");
});

async function pageRecording(wasm) {
  const ids = Array.from({ length: 5 }, (_, i) => digest(Uint8Array.of(i)));
  const query = "search:café", snapshot = graphPageSnapshot(query, ids, ids.length);
  const args = { query, ref: snapshot.ref, limit: 2, cursor: null };
  const entry = catalogEntry(wasm ?? buildSyntheticRocWasmBytes({}, {
    wants: JSON.stringify({ requests: [{ cap: "graph.get", id: "p0", args }] }),
    afterUpdateWants: '{"requests":[]}',
  }));
  entry.evidence.appId = "viewer";
  const { appId, appVersion, buildSha256 } = entry.evidence;
  const run = new RunSession({ appId, appVersion, buildSha256, seed: 13n, runId: "prior-viewer",
    guest: await WebWasmApp.fromModule(entry.module, 13n, { buildSha256 }) });
  const options = {
    admission: { publisher: "host", app: appId, buildSha256, allowed: [snapshot.ref], expires: Date.now() + 60_000 },
    policy: "viewer-policy", active: id => id === snapshot.ref, maxPageSize: 2,
    visible: (_, id) => id === snapshot.ref || ids.includes(id), resolve: () => snapshot,
    budget: { source: "viewer", maxOpen: 1, maxObjectBytes: 1 << 20, inFlightBytes: 1 << 20,
      bandwidthBytes: 1 << 20, outputBytes: 1 << 20, effects: 8 },
  };
  run.start();
  if (wasm) run.input(JSON.stringify({ query, ref: snapshot.ref }));
  const pages = createPageSession(options);
  for (let i = 0; i < (wasm ? 3 : 1); ++i) assert.equal(await pages.issue(run), 1);
  assert.equal(await pages.issue(run), 0);
  run.end();
  const { events, journalRef } = pages.finish();
  const held = { ...options, replay: events, replayRef: journalRef, budget: { ...options.budget, bandwidthBytes: 0 } };
  const bundle = run.exportBundle(), text = exportRunJson(bundle);
  const host = { archive: [entry], local: () => "active", retainedPages: () => held };
  return { ids, held, host, text, bundle };
}

test("exact page replay requires the local journal, snapshot and original ordered cursor, without live effects", async t => {
  const { ids, held, host, text, bundle } = await pageRecording();
  t.mock.method(globalThis, "fetch", assert.fail);
  const reader = { id: "never/v1", read: t.mock.fn(assert.fail) };
  const selected = [];
  const player = historicalPlayer({ ...host, adapter: reader, current: reader, retainedPages(context) {
    selected.push(context);
    return held;
  } });
  assert.deepEqual(await player.exact(text), { status: "exact", publishable: false,
    finalStateHash: bundle.frames.at(-1).stateHash, retracted: false });
  assert.deepEqual(selected, [{ release: host.archive[0].evidence,
    source: { runId: "prior-viewer", sha256: JSON.parse(text).sha256 } }]);
  await assert.rejects(player.play(text), /unsupported-effect/);
  for (const [patch, reason] of [
    [{ replay: undefined }, "missing-page-journal"], [{ replayRef: undefined }, "missing-page-journal"],
    [{ replay: [] }, "invalid-page-journal"], [{ policy: "different" }, "invalid-page-journal"],
    [{ admission: { ...held.admission, buildSha256: sha("another build") } }, "changed-release"],
    [{ visible: (_, id) => id !== ids[1] }, "invalid-page-journal"],
    [{ resolve: () => null }, "invalid-page-journal"],
  ]) {
    const result = await historicalPlayer({ ...host, retainedPages: () => ({ ...held, ...patch }) }).exact(text);
    assert.deepEqual(result, { status: "incomplete", reason, publishable: false });
  }
  const quarantined = historicalPlayer({ ...host, local: () => "quarantined", retainedPages: assert.fail });
  assert.equal((await quarantined.exact(text)).status, "inspection-only");
  const safe = historicalPlayer({ ...host, local: () => "local-retracted" });
  assert.equal((await safe.exact(text)).retracted, true);
  for (const change of [v => v.items.reverse(), v => { v.cursor.context = ids[0]; }]) {
    const { header, frames } = structuredClone(bundle);
    change(frames.find(f => f.kind === "host_event").payload.event.value);
    const result = await historicalPlayer(host).exact(exportRunJson({ header, frames }));
    assert.equal(result.reason, "changed-page");
  }
  assert.equal(fetch.mock.callCount(), 0);
  assert.equal(reader.read.mock.callCount(), 0);
});

if (process.env.ID_GRAPH_PAGES_WEB) test("retained Roc viewer verifies all three historical pages offline", async t => {
  const { host, held, text, bundle, ids } = await pageRecording(await readFile(process.env.ID_GRAPH_PAGES_WEB));
  t.mock.method(globalThis, "fetch", assert.fail);
  assert.deepEqual(bundle.frames.filter(f => f.kind === "host_event").flatMap(f => f.payload.event.value.items), ids);
  const result = await historicalPlayer(host).exact(text);
  assert.equal(result.status, "exact", result.reason);
  assert.equal(result.finalStateHash, bundle.frames.at(-1).stateHash);
  const wrong = { ...held, replay: held.replay.toReversed() };
  assert.equal((await historicalPlayer({ ...host, retainedPages: () => wrong }).exact(text)).reason, "invalid-page-journal");
  assert.equal(fetch.mock.callCount(), 0);
});
