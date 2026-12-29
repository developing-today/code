import assert from "node:assert/strict";
import test from "node:test";
import { brotliDecompressSync, zstdDecompressSync } from "node:zlib";
import { assembleBundle, extractBundle, serveBundle } from "../graph/bundle.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { readChunkedObject, storeChunkedObject } from "../graph/chunks.mjs";
import { createGraphReader } from "../player/graph-read.mjs";

const encode = s => new TextEncoder().encode(s);
const authorize = () => "public";
const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const identity = { actor: "id-publisher", role: "publisher", authority: digest(encode("grant")) };
const signer = { ...identity, key: keys.privateKey, issued: 12345 };
const trust = { ...identity, key: keys.publicKey };

function resource(label, bytes, compressed = false) {
  const file = { kind: "file", format: "bytes", hash: digest(bytes), label, size: bytes.length, sources: [] };
  return { file, bytes, object: descriptor(file), compressed };
}
const text = resource("level", encode("coordinate=0,0\n".repeat(1024)));
const sprite = resource("logo.png", Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10), true);
const empty = resource("notes", new Uint8Array());
const assemble = (items, options) => assembleBundle({ items, signer, authorize, ...options });
const extract = (bundle, store, options) => extractBundle({ ...bundle, store, authorize, trust, ...options });
const serve = (bundle, options) => serveBundle({ ...bundle, authorize, trust, ...options });

function unpack(bytes) {
  const offset = encode("id.bundle/v1\n").length;
  const length = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(offset);
  const start = offset + 4 + length;
  const header = JSON.parse(new TextDecoder().decode(bytes.subarray(offset + 4, start)));
  return { offset, header, data: bytes.subarray(start) };
}

// Simulate an authenticated producer making a malformed bundle. Receipt
// checks must not switch off descriptor, bounds or item verification.
async function rewrite(bundle, edit) {
  const { offset, header, data } = unpack(bundle.bytes);
  edit(header, data);
  const metadata = encode(JSON.stringify(header));
  const bytes = new Uint8Array(offset + 4 + metadata.length + data.length);
  bytes.set(bundle.bytes.subarray(0, offset));
  new DataView(bytes.buffer).setUint32(offset, metadata.length);
  bytes.set(metadata, offset + 4);
  bytes.set(data, offset + 4 + metadata.length);
  const hash = digest(bytes);
  const record = { ...bundle.receipt.record, hash };
  const signed = await crypto.subtle.sign("Ed25519", keys.privateKey, encode(JSON.stringify(record)));
  const signature = Buffer.from(signed).toString("hex");
  return { bytes, hash, receipt: { record, signature } };
}

test("independent assemblies share exact bytes, manifest, hash and signature regardless of input order", async () => {
  const first = await assemble([text, empty, sprite]);
  const file = Object.fromEntries(Object.entries(text.file).reverse());
  const second = await assemble([sprite, { ...text, file }, empty]);
  assert.deepEqual(first.bytes, second.bytes);
  assert.deepEqual(first.receipt, second.receipt);
  assert.equal(first.hash, digest(first.bytes));
  assert.equal(first.file.hash, first.hash);
  assert.equal(first.object, descriptor(first.file));
  assert.deepEqual(first.manifest.items.map(x => x.object), [text.object, sprite.object, empty.object].sort());
  const response = await serve(first);
  assert.match(response.headers.get("cache-control"), /^public,/);
  assert.equal(response.headers.get("x-id-bundle-hash"), first.hash);
  const store = new Map();
  const { objects } = await extractBundle({
    bytes: new Uint8Array(await response.arrayBuffer()), hash: first.hash,
    receipt: JSON.parse(response.headers.get("x-id-bundle-receipt")), trust, store, authorize,
  });
  assert.deepEqual(objects, first.manifest.items.map(x => x.object));
  first.bytes.fill(0);
  assert.ok(!store.has(first.object) && !store.has(first.hash));
  const read = createGraphReader({ digest, descriptor, objects: store, upstreams: [] });
  for (const row of [text, empty, sprite]) {
    assert.equal((await read({ ref: row.object })).ref, row.file.hash);
    assert.deepEqual(store.get(row.file.hash), row.bytes);
    assert.deepEqual(store.get(row.object).file, row.file);
  }
});

test("zstd is default, web negotiates Brotli and already-compressed media remain raw", async () => {
  for (const [target, codec, decompress] of [[undefined, "zstd", zstdDecompressSync], ["web", "brotli", brotliDecompressSync]]) {
    const bundle = await assemble([text, sprite], { target });
    const { data, header } = unpack(bundle.bytes);
    assert.deepEqual(header.manifest, bundle.manifest);
    for (const entry of bundle.manifest.items) {
      const packed = data.subarray(entry.offset, entry.offset + entry.length);
      if (entry.object === sprite.object) {
        assert.equal(entry.codec, "raw");
        assert.deepEqual(packed, sprite.bytes);
      } else {
        assert.equal(entry.codec, codec);
        assert.ok(entry.length < text.bytes.length);
        assert.deepEqual(new Uint8Array(decompress(packed)), text.bytes);
      }
    }
    const store = new Map();
    await extract(bundle, store);
    bundle.bytes.fill(0);
    assert.deepEqual(store.get(sprite.file.hash), sprite.bytes);
    assert.deepEqual(store.get(text.file.hash), text.bytes);
  }
});

test("custom bundles bind the session and enforce classification per member in both directions", async () => {
  const scope = "account-session-opaque-1";
  const items = [text, sprite];
  const classify = row => row.object === sprite.object ? "scoped" : "public";
  await assert.rejects(assemble(items, { authorize: classify }), { code: "forbidden" });
  const options = { scope, authorize: classify };
  const bundle = await assemble(items, options);
  assert.ok(!new TextDecoder().decode(bundle.bytes).includes(scope));
  const response = await serve(bundle, options);
  assert.match(response.headers.get("cache-control"), /^private, no-store/);
  const store = new Map();
  await extract(bundle, store, options);
  assert.deepEqual(store.get(sprite.file.hash), sprite.bytes);
  for (const wrong of [undefined, "account-session-opaque-2"]) {
    await assert.rejects(serve(bundle, { scope: wrong }), { code: "forbidden" });
    await assert.rejects(extract(bundle, new Map(), { scope: wrong }), { code: "forbidden" });
  }
  for (const operation of [serve, (b, o) => extract(b, new Map(), o)]) {
    const checked = [];
    await assert.rejects(operation(bundle, {
      scope,
      authorize(row, viewer) {
        checked.push([row.object, viewer]);
        return row.object === sprite.object ? false : "public";
      },
    }), { code: "forbidden" });
    assert.deepEqual(checked, bundle.manifest.items.map(x => [x.object, scope]));
  }
  await assert.rejects(serve(bundle, { scope, authorize: () => { throw Error("down"); } }), { code: "forbidden" });
});

test("verified headers exclude unsigned data and resist mutations during async checks", async () => {
  const bundle = await assemble([text]);
  const receipt = { ...structuredClone(bundle.receipt), secret: "private viewer" };
  const options = {
    ...bundle, receipt, trust,
    authorize() {
      receipt.record.actor = "replacement";
      receipt.signature = "bad";
      options.receipt = { secret: "changed" };
      options.bytes.fill(0);
      return "public";
    },
  };
  const response = await serveBundle(options);
  assert.deepEqual(JSON.parse(response.headers.get("x-id-bundle-receipt")), bundle.receipt);
  assert.equal(digest(new Uint8Array(await response.arrayBuffer())), bundle.hash);
});

test("a grant revoked while checking or extracting cannot complete a response or install a prefix", async () => {
  const bundle = await assemble([text, sprite]);
  const store = new Map();
  for (const operation of [serve, (b, o) => extract(b, store, o)]) {
    let calls = 0;
    await assert.rejects(operation(bundle, {
      authorize: () => ++calls <= 2 ? "public" : false,
    }), { code: "forbidden" });
    assert.equal(store.size, 0);
  }
  let trusts = 0;
  await assert.rejects(serve(bundle, { trust: { ...trust, accept: () => ++trusts === 1 } }), { code: "untrusted" });
});

test("a trusted peer, content address or valid signature alone does not confer publishing authority", async () => {
  const bundle = await assemble([text]);
  const stranger = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const store = new Map();
  for (const wrong of [{ key: stranger.publicKey }, { actor: "other" }, { role: "server" },
    { authority: null }, { accept: record => record.issued > signer.issued }]) {
    await assert.rejects(extract(bundle, store, { trust: { ...trust, ...wrong } }));
  }
  const receipt = structuredClone(bundle.receipt);
  receipt.record.issued++;
  await assert.rejects(extract({ ...bundle, receipt }, store), { code: "signature" });
  await assert.rejects(extract({ ...bundle, hash: digest(encode("other")) }, store), { code: "content" });
  bundle.bytes[bundle.bytes.length - 1] ^= 1;
  await assert.rejects(extract(bundle, store), { code: "content" });
  assert.equal(store.size, 0);
});

test("signed malformed manifests, bad item hashes and bounded decompression fail before installation", async () => {
  const store = new Map();
  for (const target of ["native", "web"]) {
    const bundle = await assemble([text], { target });
    await assert.rejects(extract(bundle, store, { budget: { outputBytes: text.bytes.length - 1 } }), { code: "budget" });
    const badSize = await rewrite(bundle, ({ files, manifest }) => {
      files[0].size = 2;
      manifest.items[0].object = descriptor(files[0]);
    });
    await assert.rejects(extract(badSize, store));
    const badOffset = await rewrite(bundle, ({ manifest }) => manifest.items[0].offset++);
    await assert.rejects(extract(badOffset, store), { code: "manifest" });
    const badFile = await rewrite(bundle, ({ files }) => { files[0].label = "forged"; });
    await assert.rejects(extract(badFile, store), { code: "descriptor" });
  }
  const bundle = await assemble([sprite, { ...text, compressed: true }]);
  const badHash = await rewrite(bundle, (_, data) => { data[data.length - 1] ^= 1; });
  await assert.rejects(extract(badHash, store), { code: "content" });
  await assert.rejects(assemble([text, text]), { code: "order" });
  assert.equal(store.size, 0);
});

test("CDC commitments are checked on both sides and individual local chunks serve ranges without the bundle", async () => {
  const bytes = new Uint8Array(450_000).map((_, i) => i % 251);
  const nodes = new Map(), chunks = new Map();
  const built = await storeChunkedObject([bytes], {
    putNode(id, _, data) { nodes.set(id, data); }, getNode: id => nodes.get(id),
    putChunk(hash, data) { chunks.set(hash, data); }, getChunk: hash => chunks.get(hash),
  }, { maxBytes: bytes.length });
  const row = { file: built.file, object: built.id, bytes };
  const bundle = await assemble([row]);
  assert.equal(bundle.manifest.items[0].chunkManifest, built.manifest);
  const fake = digest(encode("invalid root"));
  const file = { ...built.file, sources: ["id:chunks/v1/" + fake] };
  await assert.rejects(assemble([{ file, object: descriptor(file), bytes }]), { code: "chunk_manifest" });
  const forged = await rewrite(bundle, ({ files, manifest }) => {
    files[0].sources = file.sources;
    manifest.items[0].object = descriptor(file);
    manifest.items[0].chunkManifest = fake;
  });
  const store = new Map();
  await assert.rejects(extract(forged, store), { code: "chunk_manifest" });
  assert.equal(store.size, 0);
  await extract(bundle, store);
  bundle.bytes.fill(0);
  store.delete(built.file.hash);
  const parts = [];
  const local = {
    getNode: id => store.get(store.get(id).file.hash),
    getChunk: hash => store.get(hash),
  };
  const range = { start: 230_000, end: 370_000, maxBytes: bytes.length };
  for await (const part of readChunkedObject(local, built.id, built.file, range)) parts.push(part);
  assert.deepEqual(new Uint8Array(Buffer.concat(parts)), bytes.slice(range.start, range.end));
});
