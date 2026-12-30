// ABI boundary: pure JS node:test oracle suite for ./engine.mjs and ./saves.mjs;
// invokes no Wasm guest exports from ../../roc-world/ABI.md (`plaza_*`, v1),
// ../../roc-web-wasm/ABI.md (`web_*`, v1), or ../../roc-stdio/platform.roc.
import { test } from "node:test";
import assert from "node:assert/strict";
import { WIDTH, HEIGHT, MAX_BIRDS, createFlock, stepFlock } from "./engine.mjs";
import { MAX_BYTES, encode, decode, putSave } from "./saves.mjs";

function settings(seed, count = 3) {
  return {
    name: "Swifts 🪶 " + seed, color: "#afCCEE", seed, count,
    start: { x: 135, y: 275 }, spread: 48,
    centers: [{ x: 0, y: HEIGHT }, { x: WIDTH, y: 0 }],
    mode: ["route", "split", "orbit"][seed % 3],
    speed: 95, pull: 0.9, alignment: 1.5, cohesion: 0.5, separation: 0.2, radius: 85,
  };
}

function scene(...flocks) {
  return { flocks, selected: flocks.length - 1, rate: 0.5, trails: true, guides: false, tick: 16 };
}

test("oracle: generated scenes preserve every coordinate, heading, seed and next step", () => {
  for (let i = 1; i <= 80; i++) {
    const original = scene(createFlock(settings(i, i)), createFlock(settings(i + 1, i * 3)));
    const first = original.flocks[0];
    first.target = 1;
    for (let j = 0; j < 5; j++) stepFlock(first);
    const bytes = encode(original);
    const restored = decode(bytes);
    assert.deepEqual(encode(restored), bytes);
    for (const [j, f] of original.flocks.entries()) {
      const copy = restored.flocks[j];
      assert.deepEqual(copy.config, f.config);
      assert.deepEqual(copy.data, f.data);
      assert.notEqual(copy.data.buffer, f.data.buffer);
      assert.notEqual(copy.data.buffer, bytes);
      stepFlock(f);
      stepFlock(copy);
      assert.deepEqual(copy.data, f.data);
      assert.equal(copy.target, f.target);
      assert.equal(copy.tick, f.tick);
    }
    assert.deepEqual(encode(restored), encode(original));
  }
});

test("oracle: exactly four floats per bird, including a full-capacity flock", () => {
  const f = { config: settings(1, MAX_BIRDS), tick: 13, target: 1, data: new Float32Array(4 * MAX_BIRDS) };
  f.data.set([WIDTH, HEIGHT, -2, 1.25], f.data.length - 4);
  const bytes = encode(scene(f));
  assert.ok(bytes.byteLength < MAX_BYTES);
  assert.equal(bytes.byteLength, 16 + new DataView(bytes).getUint32(12, true) + 16 * MAX_BIRDS);
  assert.deepEqual(decode(bytes).flocks[0].data.slice(-4), f.data.slice(-4));
  assert.throws(() => encode(scene(f, createFlock(settings(2, 1)))));
});

test("oracle: no single-byte corruption, truncation, trailing bytes or legacy recording is accepted", () => {
  const bytes = new Uint8Array(encode(scene(createFlock(settings(23)))));
  for (let i = 0; i < bytes.length; i++) {
    bytes[i] ^= 1;
    assert.throws(() => decode(bytes.buffer));
    bytes[i] ^= 1;
    assert.throws(() => decode(bytes.buffer.slice(0, i)));
  }
  const expanded = new Uint8Array(bytes.length + 1);
  expanded.set(bytes);
  assert.throws(() => decode(expanded.buffer));
  bytes.set(new TextEncoder().encode("IDFLOCK1"));
  assert.throws(() => decode(bytes.buffer), /recording/);
});

// Independent bit-by-bit CRC32 to exercise the parser beyond its checksum.
function reseal(buffer) {
  let crc = -1;
  for (const b of new Uint8Array(buffer, 12)) {
    crc ^= b;
    for (let i = 0; i < 8; i++) crc = (crc >>> 1) ^ ((crc & 1) ? 0xedb88320 : 0);
  }
  new DataView(buffer).setUint32(8, ~crc, true);
  return buffer;
}

test("oracle: even checksummed files must have finite bounded states and consistent counts", () => {
  const world = scene(createFlock(settings(1)));
  const original = encode(world);
  assert.deepEqual(reseal(original.slice(0)), original);
  for (const [index, bad] of [[0, NaN], [0, -0.5], [1, HEIGHT + 1], [2, Infinity], [3, -5000]]) {
    const copy = original.slice(0);
    new DataView(copy).setFloat32(copy.byteLength - 16 + index * 4, bad, true);
    assert.throws(() => decode(reseal(copy)));
  }
  for (const [from, to] of [['"selected":0', '"selected":4'], ['"count":3', '"count":8'],
    ['"color":"#', '"color":"!'], ['"target":0', '"target":2'], ['"rate":0.5', '"rate":0.9']]) {
    const copy = original.slice(0);
    const text = new Uint8Array(copy, 16, new DataView(copy).getUint32(12, true));
    const json = new TextDecoder().decode(text);
    assert.ok(json.includes(from));
    text.set(new TextEncoder().encode(json.replace(from, to)));
    assert.throws(() => decode(reseal(copy)));
  }
  assert.deepEqual(encode(world), original);
});

test("oracle: a successful put request followed by an aborted transaction rejects the save", async () => {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "indexedDB");
  const tx = {
    error: { name: "QuotaExceededError" },
    objectStore: () => ({ put() {
      const request = {};
      queueMicrotask(() => { request.onsuccess?.(); queueMicrotask(() => tx.onabort()); });
      return request;
    } }),
  };
  Object.defineProperty(globalThis, "indexedDB", { configurable: true, value: {
    open() {
      const open = { result: { transaction: () => tx, close() {} } };
      queueMicrotask(() => open.onsuccess());
      return open;
    },
  } });
  try {
    await assert.rejects(putSave("@auto", encode(scene(createFlock(settings(2))))), /full/);
  } finally {
    if (previous) Object.defineProperty(globalThis, "indexedDB", previous);
    else delete globalThis.indexedDB;
  }
});
