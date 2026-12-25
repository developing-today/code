import test from "node:test";
import assert from "node:assert/strict";
import { inspect } from "../src/run-evidence.mjs";
import { inspectReplay, mountReplayLibrary } from "../src/replay-library.mjs";

const fixture =
  '{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":"ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c","payload":"e30=","signature":"51e27e2fbe2dbb19c96e090ad3f74fa90f967947bd2d17723c86658f91811c6a4830c3ed14636cd4477772d8b10495a99aa89929c154031e64d68c9b6f7bfd08"}';
const id = "18ee18c005fdf486188adf97a43f31bdf55a9f60aeeab08d4cb351806a6f7a86";
const bytes = new TextEncoder().encode(fixture);
const key = JSON.parse(fixture).issuer;
const viewerId = "u-" + "3".repeat(64);
const url = "/try/replay-objects/v1/";

test("Rust golden vector, changed pins and ID mismatch use the shared inspector", async () => {
  // Oracle: the detached Rust test vector and SHA-256 of its exact signed bytes.
  assert.equal((await inspectReplay(bytes, { inspect, pins: [key] }, id)).trust, "pinned");
  assert.equal((await inspectReplay(bytes, { inspect, pins: [] }, id)).trust, "foreign");
  await assert.rejects(inspectReplay(bytes, { inspect, pins: [key] }, "0".repeat(64)), /ID mismatch/);
  const forged = new TextEncoder().encode(fixture.replace("e30=", "e10="));
  assert.equal((await inspectReplay(forged, { inspect, pins: [key] })).trust, "invalid");
  await assert.rejects(inspectReplay(new Uint8Array(4 * 1024 * 1024 + 1), { inspect, pins: [] }), /4 MiB/);
});

// Only the DOM operations the view needs. No implicit HTML parsing.
class Node {
  constructor(tag) {
    this.tag = tag;
    this.children = [];
    this.ownerDocument = { createElement: (t) => new Node(t) };
  }
  append(child) {
    if (typeof child !== "string") this.children.push(child);
  }
  setAttribute(name, value) {
    this[name] = value;
  }
  replaceChildren() {
    this.children = [];
  }
  remove() {
    this.removed = true;
  }
  get childElementCount() {
    return this.children.length;
  }
  all() {
    return [this, ...this.children.flatMap((child) => child.all())];
  }
  find(text) {
    return this.all().find((el) => el.textContent === text);
  }
  byClass(name) {
    return this.all().find((el) => el.className === name);
  }
}

test("listing trust is advisory and quarantine is an explicit, reversible choice", async (t) => {
  // Oracle: a provider cannot authorize content for a reader who did not pin its signer.
  const calls = [];
  t.mock.method(globalThis, "fetch", async (path, options) => {
    calls.push(path);
    assert.equal(options.redirect, "error");
    if (path.startsWith(url + id)) return new Response(bytes);
    return Response.json({
      objects: [
        { id, trust: "official", warning: false },
        { id: "../bad", trust: "official", warning: false },
      ],
    });
  });
  const root = new Node("root");
  const app = mountReplayLibrary(root, { inspect, onSelect: () => assert.fail("untrusted replay selected") });
  await app.refresh();
  assert.equal(root.byClass("replay-list").childElementCount, 1);
  await root.find(id).onclick();
  assert.match(root.byClass("replay-status").textContent, /Hidden/);
  assert.equal(root.find("Download inert copy"), undefined);
  const toggle = root.all().find((el) => el.type === "checkbox");
  toggle.checked = true;
  await toggle.onchange();
  await root.find(id).onclick();
  assert.equal(calls.at(-1), url + id + "?includeUntrusted=1");
  assert.ok(root.find("Download inert copy"));
  assert.equal(root.find("Open replay"), undefined);
  assert.equal(
    root.all().some((el) => el.type === "file"),
    false,
  );
  toggle.checked = false;
  await toggle.onchange();
  assert.equal(root.find("Download inert copy"), undefined);
  app.destroy();
});

test("only a signed-in explicit click releases the bytes shown in the local preview", async (t) => {
  // Oracle: publication count stays zero until consent and exactly one PUT follows.
  const writes = [];
  t.mock.method(globalThis, "fetch", async (path, options) => {
    if (!options.method) return Response.json({ objects: [] });
    writes.push({ path, options });
    return Response.json({ id, trust: "official" });
  });
  const root = new Node("root");
  const app = mountReplayLibrary(root, { viewerId, inspect, pins: [key] });
  await app.refresh();
  const picker = root.all().find((el) => el.type === "file");
  picker.files = [new Blob([bytes])];
  await picker.onchange();
  assert.ok(root.find(fixture));
  assert.ok(root.find("{}"));
  const publish = root.find("Publish publicly");
  assert.equal(publish.disabled, true);
  await publish.onclick();
  assert.equal(writes.length, 0);
  const consent = root
    .byClass("replay-preview")
    .all()
    .find((el) => el.type === "checkbox");
  consent.checked = true;
  consent.onchange();
  await publish.onclick();
  await publish.onclick();
  assert.equal(writes.length, 1);
  const [{ path, options }] = writes;
  assert.equal(path, url + id);
  assert.equal(options.method, "PUT");
  assert.equal(options.headers["x-id-viewer"], viewerId);
  assert.equal(options.headers["content-type"], "application/json");
  assert.deepEqual(options.body, bytes);
  app.destroy();
});

test("provider summary is display-only and prefilled IDs require explicit inspection", async (t) => {
  // Oracle: no automatic content GET, then a matching pinned run alone reaches onSelect.
  const reads = [];
  const selected = [];
  t.mock.method(globalThis, "fetch", async (path) => {
    if (path === url)
      return Response.json({
        objects: [
          { id, trust: "official", warning: false, kind: "run", appId: "dice", score: 0, receivedAt: 0 },
        ],
      });
    reads.push(path);
    return new Response(bytes);
  });
  const root = new Node("root");
  const app = mountReplayLibrary(root, {
    inspect,
    pins: [key],
    initialId: id,
    onSelect: (e) => selected.push(e.id),
  });
  await app.refresh();
  assert.equal(reads.length, 0);
  assert.ok(root.find("run · dice · Score 0 · Received 1970-01-01T00:00:00.000Z "));
  assert.equal(root.find("Open replay"), undefined);
  await root.find("Inspect").onclick();
  assert.deepEqual(reads, [url + id]);
  root.find("Open replay").onclick();
  assert.deepEqual(selected, [id]);
  app.destroy();
});
