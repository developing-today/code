import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createPrivateKey, createPublicKey, sign as signBytes } from "node:crypto";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { descriptor, digest } from "../../../id-explorer/graph/pack.mjs";

const utf8 = text => new TextEncoder().encode(text);
const hex = bytes => Buffer.from(bytes).toString("hex");
export function helper(path, args = []) {
  const child = spawn(path, args, { stdio: ["pipe", "pipe", "inherit"] });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const exited = once(child, "exit");
  // Multiple pages can call the verifier at once. Pair replies with their
  // requests in order, even when one editor is catching up.
  let queue = Promise.resolve();
  function request(input) {
    queue = queue.then(async () => {
      child.stdin.write(JSON.stringify(input) + "\n");
      const row = await lines.next();
      assert.equal(row.done, false, "native helper stopped during " + (input.action ?? "forward"));
      return JSON.parse(row.value);
    });
    return queue;
  }
  return {
    request,
    async forward(sender, frame, doc, session, head) {
      const response = await request({ sender, frame: [...frame], doc, session, head });
      assert.equal(response.sender, sender);
      assert.deepEqual(response.frame, [...frame]);
      return new Uint8Array(response.frame);
    },
    async close() {
      child.stdin.end();
      const timeout = setTimeout(() => child.kill(), 10_000);
      try { assert.deepEqual(await exited, [0, null]); }
      finally { clearTimeout(timeout); }
    },
  };
}

// Match the isolated loopback node in collab_graph_peer.rs. This public
// fixture seed is never an admission credential outside this test.
function fixtureHost() {
  const seed = Buffer.alloc(32, 91);
  const der = Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]);
  return createPrivateKey({ key: der, format: "der", type: "pkcs8" });
}

export async function graphFixture() {
  const host = fixtureHost();
  const sign = body => hex(signBytes(null, utf8(JSON.stringify(body)), host));
  const opening = { session: crypto.randomUUID(),
    host: hex(createPublicKey(host).export({ format: "der", type: "spki" }).subarray(-32)),
    initialHead: digest(utf8("origin")).slice(-64), initialVersion: 0 };
  const pm = { content: [{ content: [{ text: "draft", type: "text" }], type: "paragraph" }], type: "doc" };
  const d = { schema: "id.collab.descriptor/v1", origin: opening.initialHead,
    owner: { kind: "namespace", id: digest(utf8("namespace")) }, mode: "rich",
    editor: { schema: "richSchema", build: digest(utf8("editor")) }, classification: "private" };
  const payload = utf8(JSON.stringify(d)), bytes = utf8(JSON.stringify(pm, null, 2));
  const doc = descriptor({ format: "record", hash: digest(payload), kind: "file",
    label: d.schema, size: payload.length, sources: [] });
  const snapshot = { schema: "id.collab.snapshot/v1", doc, classification: "private", head: d.origin,
    parents: [], through: null, snapshot: digest(bytes), bytes: bytes.length, manifest: null };
  const saved = { descriptor: d, snapshot, newVersion: snapshot.snapshot.slice(-64) };
  const authority = digest(utf8("fixture access")), proof = await sign(saved);
  return { saved, opening, pm, proof, authority, sign, snapshot, doc };
}
