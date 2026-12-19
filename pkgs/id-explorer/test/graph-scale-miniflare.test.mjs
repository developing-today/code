// Live Miniflare (workerd D1 + R2 + PublicLaunchpad SQLite DO) integration tests for M2c.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";

import { graphResponse, putChunkedPack, putLargeGraphBlob } from "../src/graph.mjs";
import { routeSaves, savePath } from "../src/save-objects.mjs";
import { descriptor, digest, pack } from "../graph/pack.mjs";
import { ok, origin, signIn, worker } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const api = origin + "/try/graph/api";
const MiB = 1024 * 1024;
const sha256Hex = (b) => createHash("sha256").update(b).digest("hex");
const enc = (c) => encodeURIComponent(JSON.stringify(c));

test("Miniflare workerd: chunked R2 upload, 206 Range/offset/If-Range/416, fail-closed 503, FTS5 room filter & 2-hop", async (t) => {
  // Oracle: exact payload slice + RFC 9110 headers in real workerd D1/R2 runtime.
  const mf = await worker(t);
  const { cookie } = await signIn(mf);
  const d1 = await mf.getD1Database("GRAPH");
  const r2 = await mf.getR2Bucket("GRAPH_BLOBS");

  // 1. Resumable upload over /try/graph/api?upload=init|part|status|complete (600 KiB across 3 chunks of 256 KiB).
  const totalSize = 600 * 1024;
  const chunkBytes = 256 * 1024;
  const payload = new Uint8Array(totalSize);
  for (let i = 0; i < totalSize; i++) payload[i] = (i * 31 + (i >> 8)) & 255;

  const initRes = await (await ok(mf.dispatchFetch(api + "?upload=init", {
    method: "POST",
    headers: { origin, cookie, "content-type": "application/json" },
    body: JSON.stringify({ totalSize, chunkBytes, expectedHash: digest(payload) }),
  }))).json();
  assert.ok(initRes.uploadId);

  for (let part = 0; part < 3; part++) {
    const start = part * chunkBytes;
    const slice = payload.subarray(start, Math.min(totalSize, start + chunkBytes));
    await ok(mf.dispatchFetch(`${api}?upload=part&id=${initRes.uploadId}&part=${part}`, {
      method: "POST",
      headers: { origin, cookie, "content-type": "application/octet-stream", "content-length": String(slice.length) },
      body: slice,
    }));
  }

  const statusRes = await (await ok(mf.dispatchFetch(`${api}?upload=status&id=${initRes.uploadId}`, {
    headers: { cookie },
  }))).json();
  assert.equal(statusRes.uploadedBytes, totalSize);
  assert.equal(statusRes.uploadedParts.length, 3);

  const done = await (await ok(mf.dispatchFetch(`${api}?upload=complete&id=${initRes.uploadId}`, {
    method: "POST",
    headers: { origin, cookie },
  }))).json();
  assert.equal(done.byteLength, totalSize);
  assert.equal(done.chunkCount, 3);

  // 2. Anonymous HTTP Range header (206) crossing chunk boundary + If-Range mismatch -> 200 + 416.
  const crossStart = chunkBytes - 20;
  const crossEnd = chunkBytes + 19;
  const rangeRes = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}`, {
    headers: { range: `bytes=${crossStart}-${crossEnd}` },
  });
  assert.equal(rangeRes.status, 206);
  assert.equal(rangeRes.headers.get("accept-ranges"), "bytes");
  assert.equal(rangeRes.headers.get("access-control-allow-origin"), "*");
  assert.equal(rangeRes.headers.get("content-range"), `bytes ${crossStart}-${crossEnd}/${totalSize}`);
  assert.deepEqual(new Uint8Array(await rangeRes.arrayBuffer()), payload.subarray(crossStart, crossEnd + 1));

  // If-Range mismatch returns full 200 representation.
  const mismatchRes = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}`, {
    headers: { range: "bytes=0-39", "if-range": '"stale-etag"' },
  });
  assert.equal(mismatchRes.status, 200);
  assert.equal((await mismatchRes.arrayBuffer()).byteLength, totalSize);

  // Signed-in ?range= and ?offset=&length= bridge src/public.ts:306 Range header stripping.
  const signedRange = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}&offset=1024&length=64`, {
    headers: { cookie },
  });
  assert.equal(signedRange.status, 206);
  assert.equal(signedRange.headers.has("access-control-allow-origin"), false);
  assert.deepEqual(new Uint8Array(await signedRange.arrayBuffer()), payload.subarray(1024, 1088));

  const queryRange = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}&range=${encodeURIComponent("bytes=-32")}`, {
    headers: { cookie },
  });
  assert.equal(queryRange.status, 206);
  assert.deepEqual(new Uint8Array(await queryRange.arrayBuffer()), payload.subarray(totalSize - 32));

  // Out-of-bounds -> 416 with Content-Range: bytes */totalSize
  const oob = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}`, {
    headers: { range: `bytes=${totalSize}-` },
  });
  assert.equal(oob.status, 416);
  assert.equal(oob.headers.get("content-range"), `bytes */${totalSize}`);

  // Corrupt chunk 0 in real Miniflare R2 -> fail closed 503.
  const chunk0Key = "public/v1/" + digest(payload.subarray(0, chunkBytes));
  const origChunk0 = new Uint8Array(await (await r2.get(chunk0Key)).arrayBuffer());
  const badChunk0 = origChunk0.slice();
  badChunk0[0] ^= 0xff;
  await r2.put(chunk0Key, badChunk0);
  assert.equal((await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}`)).status, 503);
  await r2.put(chunk0Key, origChunk0);

  // 3. Selective-room FTS5 inside live Miniflare D1 with >120 decoys in room="forum".
  const decoys = new Map();
  const decoyBlobs = new Map();
  for (let i = 0; i < 120; i++) {
    const b = new TextEncoder().encode(`quantum telemetry decoy ${i} quantum`);
    const f = { kind: "file", format: "text", label: "decoy-" + i, size: b.length, hash: digest(b), sources: [] };
    decoys.set(descriptor(f), f);
    decoyBlobs.set(f.hash, b);
  }
  await putChunkedPack(d1, r2, { objects: decoys, blobs: decoyBlobs }, {
    actor: "u-" + "a".repeat(64),
    room: "forum",
    created: Date.now(),
  });
  const targetPost = await (await ok(mf.dispatchFetch(api, {
    method: "POST",
    headers: { origin, cookie, "content-type": "application/json" },
    body: JSON.stringify({ room: "maps", text: "quantum selective room hit one", nonce: crypto.randomUUID() }),
  }))).json();
  const targetPost2 = await (await ok(mf.dispatchFetch(api, {
    method: "POST",
    headers: { origin, cookie, "content-type": "application/json" },
    body: JSON.stringify({ room: "maps", text: "quantum selective room hit two", nonce: crypto.randomUUID() }),
  }))).json();
  const foundMaps = await (await ok(mf.dispatchFetch(`${api}?q=quantum&room=maps&limit=1`))).json();
  assert.equal(foundMaps.items.length, 1);
  assert.ok(foundMaps.next != null && !String(foundMaps.next).startsWith("like:"),
    `Expected live workerd D1 FTS5 cursor (non-like:), got ${foundMaps.next}`);
  const foundMaps2 = await (await ok(mf.dispatchFetch(`${api}?q=quantum&room=maps&limit=1&cursor=${encodeURIComponent(foundMaps.next)}`))).json();
  assert.deepEqual(new Set([...foundMaps.items, ...foundMaps2.items].map((x) => x.id)), new Set([targetPost.id, targetPost2.id]));

  // RFC 9110 length=0 -> 416 with bytes */totalSize inside live workerd.
  const zeroSlice = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}&offset=10&length=0`);
  assert.equal(zeroSlice.status, 416);
  assert.equal(zeroSlice.headers.get("content-range"), `bytes */${totalSize}`);

  // 4. 2-hop traversal inside live Miniflare D1 via HTTP GET ?node=...&hops=2.
  const b1 = new TextEncoder().encode("hop-node-1"), b2 = new TextEncoder().encode("hop-node-2"), b3 = new TextEncoder().encode("hop-node-3");
  const n1 = { kind: "file", format: "text", label: "n1", size: b1.length, hash: digest(b1), sources: [] };
  const n2 = { kind: "file", format: "text", label: "n2", size: b2.length, hash: digest(b2), sources: [] };
  const n3 = { kind: "file", format: "text", label: "n3", size: b3.length, hash: digest(b3), sources: [] };
  const i1 = descriptor(n1), i2 = descriptor(n2), i3 = descriptor(n3);
  const e12 = { kind: "link", from: i1, to: i2, relation: "step", note: "" };
  const e23 = { kind: "link", from: i2, to: i3, relation: "step", note: "" };
  const st = {
    objects: new Map([[i1, n1], [i2, n2], [i3, n3], [descriptor(e12), e12], [descriptor(e23), e23]]),
    blobs: new Map([[n1.hash, b1], [n2.hash, b2], [n3.hash, b3]]),
  };
  await ok(mf.dispatchFetch(api + "?room=connections", {
    method: "POST",
    headers: { origin, cookie, "content-type": "application/octet-stream" },
    body: pack(st, true),
  }));
  const twoHop = await (await ok(mf.dispatchFetch(`${api}?node=${encodeURIComponent(i1)}&hops=2`))).json();
  assert.equal(twoHop.hops, 2);
  assert.equal(twoHop.items.length, 1);
  assert.equal(twoHop.items[0].target, i3);
});

test("Miniflare workerd: Private Saves >32 MiB chunked upload, 206 Range, quota, compact & 32 MiB+1 write refusal", async (t) => {
  // Oracle: DO SQLite + R2 persistence with >32 MiB chunked manifest and strict legacy 32 MiB write guard.
  const mf = await worker(t);
  const { actor, cookie } = await signIn(mf);
  const url = origin + "/try/store/saves";
  const send = async (fields, body, extraHeaders = {}) => mf.dispatchFetch(url, {
    method: "POST",
    body,
    headers: {
      origin,
      cookie,
      "content-type": "application/octet-stream",
      "x-id-save": enc({ owner: actor, kind: "flight", ...fields }),
      ...extraHeaders,
    },
  });

  // Legacy single-POST write > 32 MiB still returns 413 without reading the body
  // (isolated from Miniflare/Undici early-response teardown, matching upstream 2b746e35).
  const oversizeReq = new Request(origin + savePath, {
    method: "POST",
    body: new Uint8Array(32 * MiB + 1),
    headers: {
      origin,
      "content-type": "application/octet-stream",
      "content-length": String(32 * MiB + 1),
      "x-id-save": enc({ owner: actor, kind: "flight", op: "write", name: "too-big", base: null, hash: "a".repeat(64) }),
    },
  });
  const oversizeRes = await routeSaves(oversizeReq, {
    idFromName() { assert.fail("Rejected >32 MiB save reached tenant selection"); },
  }, { id: actor, guest: false });
  assert.equal(oversizeReq.bodyUsed, false);
  assert.equal(oversizeRes.status, 413);

  // Chunked 40 MiB upload across 5 parts x 8 MiB inside live workerd DO + R2.
  const partSize = 8 * MiB;
  const totalSize = 40 * MiB;
  const partBuf = new Uint8Array(partSize);
  for (let i = 0; i < 5; i++) partBuf[i] = i + 1;
  const partSha = sha256Hex(partBuf);

  // Per-chunk SHA-256 is verified on upload_part and read(); top-level hash is client-declared metadata for multi-part saves.
  const declaredHash = sha256Hex(new TextEncoder().encode("forty-mib-flight-declared-id"));
  const init = await (await ok(send({
    op: "upload_init",
    name: "forty-mib-flight",
    base: null,
    totalSize,
    chunkBytes: partSize,
    hash: declaredHash,
  }))).json();

  for (let idx = 0; idx < 5; idx++) {
    const partRes = await send({ op: "upload_part", uploadId: init.uploadId, idx, hash: partSha }, partBuf);
    assert.equal(partRes.status, 200);
  }
  const commitRes = await (await ok(send({
    op: "upload_commit", uploadId: init.uploadId, name: "forty-mib-flight", base: null,
  }))).json();
  assert.equal(commitRes.item.size, totalSize);

  // HTTP 206 Range read via c.range across parts 1 and 2 (offset 16 MiB - 8, len 16).
  const rStart = 2 * partSize - 8;
  const rEnd = 2 * partSize + 7;
  const rangeResp = await send({
    op: "read",
    name: "forty-mib-flight",
    rev: commitRes.item.rev,
    range: `bytes=${rStart}-${rEnd}`,
  });
  assert.equal(rangeResp.status, 206);
  assert.equal(rangeResp.headers.get("accept-ranges"), "bytes");
  assert.equal(rangeResp.headers.get("content-range"), `bytes ${rStart}-${rEnd}/${totalSize}`);
  const gotSlice = new Uint8Array(await rangeResp.arrayBuffer());
  assert.equal(gotSlice.length, 16);
  assert.deepEqual(gotSlice.subarray(8, 13), Uint8Array.of(1, 2, 3, 4, 5));

  const qRes = await (await ok(send({ op: "quota" }))).json();
  assert.equal(qRes.quota.chunkedBytes, totalSize);
  assert.equal(qRes.quota.maxChunkedObject, 2 * 1024 * MiB);

  const compRes = await (await ok(send({ op: "compact" }))).json();
  assert.equal(compRes.reclaimedNames, 0);
});

test("Miniflare multi-D1 GRAPH_SHARDS routing & federatedFeed across two isolated D1 bindings", async (t) => {
  // Oracle: multi-shard workerd D1 routing equals single-shard sorted union.
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true, write: false, external: ["cloudflare:*", "node:*"],
  });
  const options = {
    cf: {},
    workers: [{
      name: "launchpad",
      modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      d1Databases: { GRAPH: "g0", GRAPH_SHARD_1: "g1" },
      r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());

  const g0 = await mf.getD1Database("GRAPH");
  const g1 = await mf.getD1Database("GRAPH_SHARD_1");
  const blobs = await mf.getR2Bucket("GRAPH_BLOBS");
  const env = {
    GRAPH: g0,
    GRAPH_SHARD_1: g1,
    GRAPH_BLOBS: blobs,
    GRAPH_SHARDS: JSON.stringify({
      epoch: 1,
      rooms: { chat: "GRAPH", forum: "GRAPH_SHARD_1" },
      shards: [
        { id: "s0", binding: "GRAPH", epoch: 1, state: "active" },
        { id: "s1", binding: "GRAPH_SHARD_1", epoch: 1, state: "active" },
      ],
    }),
  };
  const actor = { id: "u-" + "f".repeat(64), guest: false };
  const post = (room, text) => {
    const body = JSON.stringify({ room, text, nonce: crypto.randomUUID() });
    return graphResponse(new Request(api, {
      method: "POST",
      headers: { origin, "content-type": "application/json", "content-length": String(Buffer.byteLength(body)) },
      body,
    }), env, actor, () => true);
  };

  const pChat = await (await ok(post("chat", "Shard 0 chat post"))).json();
  const pForum = await (await ok(post("forum", "Shard 1 forum post"))).json();

  const recent = await (await ok(graphResponse(new Request(api + "?feed=recent&limit=10"), env))).json();
  assert.deepEqual(new Set(recent.items.map((x) => x.id)), new Set([pChat.id, pForum.id]));
  assert.equal((await ok(graphResponse(new Request(api + `?id=${encodeURIComponent(pForum.id)}`), env))).status, 200);
});

test("Miniflare D1: 8,500 unique pack hashes in two reads, including promoted manifests", async (t) => {
  const mf = await worker(t);
  const d1 = await mf.getD1Database("GRAPH");
  const r2 = await mf.getR2Bucket("GRAPH_BLOBS");
  let reads = 0, rejectAt = 0;
  const db = {
    batch: (batch) => d1.batch(batch),
    prepare(sql) {
      const statement = d1.prepare(sql);
      if (!/^SELECT/i.test(sql.trim())) return statement;
      return {
        bind(...args) {
          const bound = statement.bind(...args);
          return {
            async all() {
              if (++reads === rejectAt) throw Error("interrupted lookup");
              return bound.all();
            },
          };
        },
      };
    },
  };
  const blobs = new Map();
  for (let i = 0; i < 8500; i++) {
    const bytes = new TextEncoder().encode("tiny-" + i);
    blobs.set(digest(bytes), bytes);
  }
  const entries = [...blobs];
  const [hash, bytes] = entries[5000];
  const file = { kind: "file", format: "text", label: "promoted", size: bytes.length, hash, sources: [] };
  const objects = new Map([[descriptor(file), file]]);
  // Put a manifest at the first slot of the second page, and inline data
  // at the end of both pages. A partial lookup must not publish new rows.
  const manifest = await putLargeGraphBlob(db, r2, bytes);
  assert.equal(manifest.contentId, hash);
  // The manifest itself has a JSON blob, distinct from the promoted root.
  assert.ok(await d1.prepare("SELECT 1 FROM blobs WHERE hash = ?").bind(manifest.object.hash).first());
  await putChunkedPack(db, r2, { objects, blobs: new Map([entries[4999], entries[8499]]) });
  reads = 0;
  rejectAt = 2;
  await assert.rejects(putChunkedPack(db, r2, { objects, blobs }), /interrupted lookup/);
  assert.equal((await d1.prepare("SELECT count(*) n FROM blobs").first()).n, 3);

  rejectAt = 0;
  reads = 0;
  const initial = await putChunkedPack(db, r2, { objects, blobs });
  assert.equal(reads, 2);
  assert.equal(initial.dedupedBlobs, 3);
  assert.equal((await d1.prepare("SELECT count(*) n FROM blobs").first()).n, 8500);
  assert.equal(await d1.prepare("SELECT 1 FROM blobs WHERE hash = ?").bind(hash).first(), null);

  reads = 0;
  const replay = await putChunkedPack(db, r2, { objects, blobs });
  assert.equal(reads, 2);
  assert.equal(replay.dedupedBlobs, 8500);
  reads = 0;
  const forced = await putChunkedPack(db, r2, { objects, blobs: new Map([entries[0]]) }, { dedupeExisting: false });
  assert.equal(reads, 0);
  assert.equal(forced.dedupedBlobs, 0);
});
