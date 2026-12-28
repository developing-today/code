import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { tools } from "../player/touch/tools.mjs";
import { captureFormDemo, formDemo } from "../scripts/builtin-form-demos.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { submitForms } from "./play-catalog.mjs";
import { setup, sha } from "./release-fixture.mjs";

test("built-in form demos contain only the publisher's examples for browser apps", async () => {
  const registry = JSON.parse(await readFile("src/packaged.json"));
  for (const id of Object.keys(tools)) {
    assert.equal(registry.filter(x => x.id === id && !x.service).length, 1, id);
    const { actions } = formDemo(id);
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
  assert.deepEqual(words("dice-notation-lab"), ["dice 4d6kh3", "roll 2d20+5"]);
  assert.deepEqual(words("laundry-symbols"), ["decode wash40 nobleach tumblelow ironlow"]);
  assert.deepEqual(words("mind-map").map(x => JSON.parse(x).kind), ["AddCrossLink", "Rename"]);
  assert.deepEqual(words("sketch").map(x => JSON.parse(x).kind), ["AddShape", "CopyOwnStroke"]);
  assert.deepEqual(words("jira").map(x => JSON.parse(x).title), ["Plan a trip"]);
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

// Explicit opt-in for the isolated Fleet build of our own sources only.
const requested = process.env.ID_FORM_DEMOS;
if (requested) for (const id of requested === "all" ? Object.keys(tools) : requested.split(",")) {
  const { actions } = formDemo(id);
  test("#32440 " + id + " retains its first-party form demo with its exact build", async t => {
    const root = join("../id/apps", id, "web");
    const bytes = new Uint8Array(await readFile(join(root, id + "-web.wasm")));
    const source = new Uint8Array(await readFile(join(root, "main.roc")));
    assert.equal(await submitForms(id, bytes), tools[id].length);
    const f = await builtIn(t, { storeName: id, bytes, source, maxBytes: 24 << 20, actions });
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
  });
}
