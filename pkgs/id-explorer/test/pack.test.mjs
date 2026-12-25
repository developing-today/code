import assert from "node:assert/strict";
import test from "node:test";

import { MAX_PACK, codepointOrder, descriptor, digest, merge, pack, unpack } from "../graph/pack.mjs";

const encode = text => new TextEncoder().encode(text);
const bytes = encode("a\0🌿\n");
const hash = digest(bytes);
const file = { kind: "file", hash, size: bytes.length, label: "note", format: "text", sources: [] };
const alias = { ...file, label: "copy", sources: ["\ue000", "🌿"] };
const id = descriptor(file);
const other = descriptor(alias);
const link = { kind: "link", from: id, to: other, relation: "alias", note: '"same"\n' };

function state(objects, data = []) {
  return {
    objects: new Map(objects.map(obj => [descriptor(obj), obj])),
    blobs: new Map(data.map(blob => [digest(blob), blob])),
  };
}

// Independent framing oracle: ASCII magic, big-endian header length, UTF-8 then raw bytes.
function frame(header, payload = []) {
  const text = encode(header);
  const size = Buffer.alloc(4);
  size.writeUInt32BE(text.length);
  return Uint8Array.from([...encode("id.graph-pack/v1\n"), ...size, ...text, ...payload]);
}

test("canonical descriptor and pack match the Python field order and Unicode scalar ordering", () => {
  assert.equal(digest(new Uint8Array()), "content/raw-blake3-256." +
    "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");
  assert.deepEqual(["🌿", "\ue000"].sort(codepointOrder), alias.sources);
  const json = '{"format":"text","hash":"' + hash + '","kind":"file","label":"copy","size":7,"sources":["\ue000","🌿"]}';
  assert.equal(other, digest(encode(json)));
  const wire = frame('{"full":true,"objects":{"' + other + '":' + json + '}}', bytes);
  assert.deepEqual(pack(state([alias], [bytes]), true), wire);
  // A Node Buffer slice may start in the middle of a larger backing store.
  const input = Buffer.concat([Buffer.of(1), wire]).subarray(1);
  const decoded = unpack(input);
  input.fill(0);
  assert.deepEqual(decoded, state([alias], [bytes]));
});

test("reference packs retain annotations and merging full packs hydrates shared content once", () => {
  const all = state([file, alias, link], [bytes]);
  const refs = unpack(pack(all));
  assert.deepEqual(refs, state([file, alias, link]));
  assert.throws(() => pack(refs, true));
  const hydrated = merge(refs, unpack(pack(state([file], [bytes]), true)));
  assert.deepEqual(hydrated, all);
  assert.deepEqual(merge(hydrated, refs), all);
  assert.deepEqual(merge(state([file, alias]), state([link], [bytes])), all);
  const wire = pack(hydrated, true);
  assert.equal(wire.length, pack(refs).length - 1 + bytes.length);
  assert.deepEqual(wire, pack(state([link, alias, file], [bytes]), true));
  assert.deepEqual(unpack(wire), all);
  hydrated.objects.get(other).sources.pop();
  hydrated.blobs.get(hash).fill(0);
  assert.deepEqual(refs, state([file, alias, link]));
  assert.deepEqual(all.blobs.get(hash), encode("a\0🌿\n"));
});

test("zero-length and arbitrary binary payloads round-trip in digest order", () => {
  const payloads = [new Uint8Array(), Uint8Array.of(0, 255, 128), bytes];
  const model = state(payloads.map(blob => ({ ...file, hash: digest(blob), size: blob.length })), payloads);
  const wire = pack(model, true);
  const suffix = [...model.blobs.keys()].sort().flatMap(key => [...model.blobs.get(key)]);
  assert.deepEqual([...wire.slice(-suffix.length)], suffix);
  assert.deepEqual(unpack(wire), model);
});

test("noncanonical headers and a bit flip at each byte position are rejected", () => {
  for (const header of [
    '{"full":false, "objects":{}}', '{"objects":{},"full":false}',
    '{"full":true,"full":false,"objects":{}}', '{"full":0,"objects":{}}',
    '{"full":false,"objects":{},"extra":1}', '{"full":false,"objects":[]}',
    '\ufeff{"full":false,"objects":{}}',
  ]) assert.throws(() => unpack(frame(header)));
  const wire = pack(state([alias], [bytes]), true);
  for (let i = 0; i < wire.length; i++) {
    const bad = wire.slice();
    bad[i] ^= 1;
    assert.throws(() => unpack(bad));
  }
  assert.throws(() => unpack(wire.slice(0, -1)));
  assert.throws(() => unpack(Uint8Array.of(...wire, 0)));
});

test("unresolved links, conflicts and invalid inputs cannot be hidden by merging", () => {
  for (const patch of [
    { size: false }, { size: -1 }, { size: 2 ** 53 }, { size: 1.5 }, { extra: true },
    { label: "\udfff" }, { label: "\u001c" }, { label: "🌿".repeat(257) },
    { sources: ["🌿", "\ue000"] }, { sources: ["a", "a"] }, { hash: hash.toUpperCase() },
  ]) assert.throws(() => descriptor({ ...file, ...patch }));
  assert.throws(() => pack(state([link])));
  assert.throws(() => merge(state([file]), state([{ ...alias, size: 0 }])));
  const bad = state([file], [bytes.slice()]);
  bad.blobs.get(hash)[0] ^= 1;
  assert.throws(() => merge(bad, state([file], [bytes])));
  assert.throws(() => pack(bad, true));
  assert.throws(() => merge(state([]), state([], [bytes])));
});

test("browser limits count the header, deduplicate IDs and allow large references", () => {
  const large = state([{ ...file, size: 1 << 30 }]);
  assert.deepEqual(unpack(pack(large)), large);
  // References may describe files past 1 GiB, up to the shared safe-integer limit.
  for (const size of [2 ** 30 + 1, 5 * 2 ** 30, Number.MAX_SAFE_INTEGER]) {
    const huge = state([{ ...file, size }]);
    assert.deepEqual(unpack(pack(huge)), huge);
  }
  assert.throws(() => pack(large, true), /16 MiB/);
  assert.throws(() => unpack(new Uint8Array(MAX_PACK + 1)), /16 MiB/);
  const atLimit = state(Array.from({ length: 1000 }, (_, i) => ({ ...file, label: String(i) })));
  assert.equal(merge(atLimit, atLimit).objects.size, 1000);
  assert.throws(() => merge(atLimit, state([file])));
});

const [from, to] = [id, other].sort();
const shared = { ...link, from, to, undirected: true };
const weight = { kind: "property", subject: descriptor(shared), key: "weight", value: 3 };

test("properties, links as endpoints, symmetric facts and directed pairs retain separate IDs", () => {
  // Oracle: Python's sorted JSON keys, with one ID per assertion and one blob per hash.
  const raw = '{"from":"' + from + '","kind":"link","note":"\\"same\\"\\n","relation":"alias","to":"' +
    to + '","undirected":true}';
  assert.equal(descriptor(shared), digest(encode(raw)));
  assert.equal(descriptor(weight), digest(encode('{"key":"weight","kind":"property","subject":"' +
    descriptor(shared) + '","value":3}')));
  const reverse = { ...link, from: link.to, to: link.from };
  const meta = { ...weight, subject: descriptor(weight), key: "reviewed", value: false };
  const annotation = { ...link, from: descriptor(link), to: descriptor(meta) };
  const all = [file, alias, link, reverse, shared, weight, meta, annotation, { ...weight, value: "3" }];
  const refs = state(all);
  assert.equal(refs.objects.size, all.length);
  assert.deepEqual(merge(state([file, alias, link, reverse]), state(all.slice(4))), refs);
  const full = state(all, [bytes]);
  for (const complete of [true, false]) {
    const wire = pack(full, complete);
    const magic = encode("id.graph-pack/v2\n");
    assert.deepEqual(wire.subarray(0, magic.length), magic);
    assert.deepEqual(unpack(wire), complete ? full : refs);
    assert.deepEqual(wire, pack(state([...all].reverse(), [bytes]), complete));
    wire.set(encode("id.graph-pack/v1\n"));
    assert.throws(() => unpack(wire), /version/);
  }
  const legacy = pack(state([file, alias, link]));
  legacy.set(encode("id.graph-pack/v2\n"));
  assert.throws(() => unpack(legacy), /version/);
});

test("v2 rejects malformed descriptors and unresolved property subjects", () => {
  for (const undirected of [false, null, 1, "true", undefined])
    assert.throws(() => descriptor({ ...shared, undirected }));
  assert.throws(() => descriptor({ ...shared, from: to, to: from }));
  assert.throws(() => pack(state([file, alias, weight])), /subject/);
  assert.throws(() => merge(state([file]), state([weight])), /subject/);
  for (const patch of [{ key: "" }, { key: "墨".repeat(43) }, { unknown: false }, { subject: "bogus" }])
    assert.throws(() => descriptor({ ...weight, ...patch }));
  for (const value of [null, {}, [], 1.5, 2 ** 53, -(2 ** 53), NaN, Infinity, "\udfff", "🌱".repeat(1025)])
    assert.throws(() => descriptor({ ...weight, value }));
});

test("scalar round trips preserve Unicode, empty text, safe integers and booleans", () => {
  // Oracle: the original typed value and independently constructed v1 file.
  const values = ["", "  ", "🌱".repeat(1024), Number.MIN_SAFE_INTEGER, Number.MAX_SAFE_INTEGER, true, false];
  for (let i = 0; i < 128; i++) values.push(i, String(i));
  const props = values.map(value => ({ ...weight, key: "id", subject: id, value }));
  const graph = state([file, ...props]);
  assert.equal(graph.objects.size, values.length + 1);
  assert.deepEqual(unpack(pack(graph)), graph);
});
