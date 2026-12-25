import { test } from "node:test";
import assert from "node:assert/strict";
import { websocketMetadata } from "./godot-websocket-metadata.mjs";

function frame(text, { masked = false, opcode = 1, fin = true } = {}) {
  const payload = Buffer.from(text);
  const long = payload.length >= 126;
  const head = Buffer.alloc((long ? 4 : 2) + (masked ? 4 : 0));
  head[0] = (fin ? 128 : 0) | opcode;
  head[1] = (masked ? 128 : 0) | (long ? 126 : payload.length);
  if (long) head.writeUInt16BE(payload.length, 2);
  if (masked) {
    const at = long ? 4 : 2;
    Buffer.from([1, 2, 3, 4]).copy(head, at);
    for (let i = 0; i < payload.length; i++) payload[i] ^= head[at + (i % 4)];
  }
  return Buffer.concat([head, payload]);
}

test("oracle: split/coalesced masked WS bytes yield allowlisted metadata only", () => {
  const observer = websocketMetadata();
  const join = frame(JSON.stringify({ type: "join", capability: "secret-token" }), { masked: true });
  const error = frame(JSON.stringify({ type: "error", message: "secret-token" }));
  const original = Buffer.from(join);
  observer.observe(join.subarray(0, 3));
  observer.observe(Buffer.concat([join.subarray(3), error]));
  assert.deepEqual(join, original, "passive observation must not change forwarded bytes");
  assert.deepEqual(observer.report.frames.map(f => f.type), ["join", "error"]);
  assert.equal(observer.report.frames[0].missing_hash, true);
  assert.equal(JSON.stringify(observer.report).includes("secret-token"), false);
});

test("oracle: extended length and hash presence are decoded without values", () => {
  const observer = websocketMetadata();
  observer.observe(frame(JSON.stringify({ type: "join", expected_module_hash: "a".repeat(256) }), { masked: true }));
  assert.equal(observer.report.frames[0].missing_hash, false);
  assert.equal(observer.report.frames[0].type, "join");
});

test("oracle: control/fragmented/untrusted types never disclose payload", () => {
  const observer = websocketMetadata();
  for (const options of [{ opcode: 8 }, { fin: false }, {}]) {
    observer.observe(frame('{"type":"private-value"}', options));
  }
  assert.equal(JSON.stringify(observer.report).includes("private-value"), false);
  assert.equal(observer.report.frames.some(f => "type" in f), false);
});

test("oracle: buffered bytes and metadata records are bounded", () => {
  const observer = websocketMetadata();
  for (let i = 0; i < 100; i++) observer.observe(frame('{}'));
  assert.equal(observer.report.frames.length, 32);
  observer.observe(Buffer.alloc(1_000_001));
  assert.equal(observer.report.overflow, true);
});
