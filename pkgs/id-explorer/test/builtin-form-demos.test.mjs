import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { tools } from "../player/touch/tools.mjs";
import { browserFolder } from "../scripts/browser-sources.mjs";
import { captureFormDemo, formDemo } from "../scripts/builtin-form-demos.mjs";
import { paired, profile, reportProfiles } from "./builtin-demo-profiles.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { submitForms } from "./play-catalog.mjs";
import { setup, sha } from "./release-fixture.mjs";

test("built-in form demos contain only the publisher's examples for browser apps", async () => {
  const registry = JSON.parse(await readFile("src/packaged.json"));
  const localPresets = new Set([
    "issue-board",
    "sticky-didit",
    "irc",
    "lounge",
    "vault",
    "workspace-pages",
    "forums",
    "microblog",
    "photo-feed",
    "guildhall-frontier",
  ]);
  for (const id of Object.keys(tools)) {
    assert.equal(registry.filter(x => x.id === id && !x.service).length, 1, id);
    const { seed, actions } = formDemo(id);
    assert.equal(seed, localPresets.has(id) ? "18446744073709551615" : "13", id);
    assert.ok(actions.length > 0 && actions.length <= 1024, id);
    for (const action of actions) {
      assert.equal(action.op, "input");
      assert.equal(action.participant, 1);
      assert.equal(typeof action.text, "string");
    }
  }
  assert.throws(() => formDemo("constructor"), /builtin-form/);
  assert.throws(() => formDemo("not-a-tool"), /builtin-form/);
  const words = id => formDemo(id).actions.map(a => a.text);
  assert.deepEqual(words("timers"), ["manual 1766560000000", "start tea 4m", "pomodoro 25 5 15 4", "pause tea"]);
  assert.equal(browserFolder("notes-wall"), "examples/tutorials/notes-wall");
  assert.deepEqual(words("dice-notation-lab"), ["dice 4d6kh3", "roll 2d20+5"]);
  assert.deepEqual(words("laundry-symbols"), ["decode wash40 nobleach tumblelow ironlow"]);
  assert.deepEqual(words("mind-map").map(x => JSON.parse(x).kind), ["AddCrossLink", "Rename"]);
  assert.deepEqual(words("sketch").map(x => JSON.parse(x).kind), ["AddShape", "CopyOwnStroke"]);
  assert.equal(JSON.parse(words("issue-board")[0]).title, "Plan a trip");
  assert.deepEqual(words("issue-board").slice(1), ["move 1 backlog", "list"]);
});

test("catalog metadata cannot replace admission or the selected artifact", async t => {
  const f = await setup(t, "first-party", true);
  const entry = { id: "bill-split", service: false, wasmSha256: sha(f.wasm.bytes) };
  const release = { ...f.status.packet, bytes: f.wasm.bytes };
  const before = f.status.workers;
  for (const changes of [{ service: true }, { wasmSha256: "0".repeat(64) }, { id: "unknown" }])
    await assert.rejects(captureFormDemo({ ...entry, ...changes }, release, f.host), /builtin-form/);
  for (const changes of [{ route: "reviewed" }, { sourceId: null }])
    await assert.rejects(captureFormDemo(entry, { ...release, ...await f.reissue(changes) }, f.host), /builtin-form-release/);
  assert.equal(f.status.workers, before);
  const { object, summary } = await captureFormDemo(entry, release, f.host);
  assert.ok(summary.replayed && summary.restored);
  assert.equal(summary.demo, object.id);
  const altered = release.bytes.slice();
  altered[0] ^= 1;
  await assert.rejects(captureFormDemo(entry, { ...release, bytes: altered }, f.host), /artifact/);
});

test("each opening contributes once and absent warm fetches have no timing samples", async t => {
  const id = "bill-split";
  const { actions } = formDemo(id);
  const rows = await paired(await builtIn(t, { storeName: id, actions }), id, actions.length);
  assert.equal(profile(rows, "cold", [id]).fetchMs.n, 1);
  const warm = profile(rows, "warm", [id]);
  assert.deepEqual(warm.fetchMs, { n: 0, p50: null, p90: null, p99: null });
  assert.deepEqual(warm.bootBytes, { n: 1, p50: null, p90: null, p99: null });
});

test("profiles reject missing, duplicate or mismatched openings before emitting either cache state", () => {
  const cold = { id: "a", cache: "cold", appId: "app", buildSha256: "build", variantHash: "variant", demoId: "demo" };
  const warm = { ...cold, cache: "warm" };
  assert.throws(() => profile([cold], "cold", ["a"]), /missing demo sample/);
  assert.throws(() => profile([cold, warm], "cold", ["a", "b"]), /missing demo sample/);
  assert.throws(() => profile([cold, cold], "warm", ["a"]), /duplicate demo sample/);
  assert.throws(() => profile([cold, warm, warm], "cold", ["a"]), /duplicate demo sample/);
  assert.throws(() => profile([cold, warm], "cold", ["a", "a"]), /duplicate selected demo/);
  assert.throws(() => profile([cold, { ...warm, id: "b" }], "cold", ["a"]), /unexpected demo sample/);
  for (const key of ["appId", "buildSha256", "variantHash", "demoId"])
    assert.throws(() => profile([cold, { ...warm, [key]: "other" }], "cold", ["a"]), /mismatched/);
});

const samples = [];
// Explicit opt-in for the isolated Fleet build of our own sources only.
const requested = process.env.ID_FORM_DEMOS;
const ids = requested === "all" ? Object.keys(tools) : requested ? requested.split(",") : [];
for (const id of ids) {
  const { seed, actions } = formDemo(id);
  test("#32440 " + id + " retains its first-party form demo with its exact build", async t => {
    const root = join("../id", browserFolder(id), "web");
    const bytes = new Uint8Array(await readFile(join(root, id + "-web.wasm")));
    const source = new Uint8Array(await readFile(join(root, "main.roc")));
    assert.equal(await submitForms(id, bytes), tools[id].length);
    const f = await builtIn(t, { storeName: id, bytes, source, maxBytes: 24 << 20, seed, actions });
    assert.equal(f.pack.evidence.seed, seed);
    const entry = { id, service: false, wasmSha256: sha(bytes) };
    const { object, summary } = await captureFormDemo(entry, { ...f.status.packet, bytes }, f.namesHost);
    assert.equal(object.id, f.demo.id);
    assert.equal(summary.buildSha256, entry.wasmSha256);
    assert.ok(summary.restored && summary.replayed);
    const proof = await f.index.promote(f.first, f.host, null);
    f.host.obtain = () => assert.fail("source offline");
    const readback = await f.index.open(f.first, f.host);
    assert.equal(readback.evidence, proof.evidence);
    assert.deepEqual((await readback.read(object.id)).bytes, object.bytes);
    assert.ok((await f.first.checkDemo(object.id)).summary.replayed);
    const rows = await paired(f, id, actions.length);
    samples.push(...rows);
    t.diagnostic(JSON.stringify({ id, build: entry.wasmSha256, demo: object.id, variant: rows[0].variantHash }));
  });
}

if (requested) test("report complete build pairs separately for each cache state", t => reportProfiles(t, samples, ids));
