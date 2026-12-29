// Live Miniflare (workerd D1 + R2 + PublicLaunchpad SQLite DO) integration tests for M2c.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { build } from "esbuild";

import {
  graphResponse,
  MAX_UPLOAD_PART_BYTES_PER_MIN,
  MAX_UPLOAD_PART_OPS_PER_MIN,
  putChunkedPack,
  putLargeGraphBlob,
} from "../src/graph.mjs";
import { routeSaves, savePath } from "../src/save-objects.mjs";
import { descriptor, digest, pack } from "../graph/pack.mjs";
import { ok, origin, signIn, worker } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const api = origin + "/try/graph/api";
const MiB = 1024 * 1024;
const sha256Hex = (b) => createHash("sha256").update(b).digest("hex");
const enc = (c) => encodeURIComponent(JSON.stringify(c));

test("Miniflare workerd: empty inline data and HTTP range responses by both identities", async t => {
  const mf = await worker(t);
  const db = await mf.getD1Database("GRAPH");
  const bucket = await mf.getR2Bucket("GRAPH_BLOBS");
  const data = new Uint8Array(), hash = digest(data);
  const file = { kind: "file", format: "text", label: "empty", size: 0, sources: [], hash };
  await putChunkedPack(db, bucket, [file], { blobs: new Map([[hash, data]]) });
  const row = await db.prepare("SELECT typeof(data) AS storage FROM blobs WHERE hash=?").bind(hash).first();
  assert.equal(row.storage, "blob");
  for (const ref of [hash, descriptor(file)]) {
    const url = api + "?blob=" + encodeURIComponent(ref);
    const live = await mf.dispatchFetch(url);
    assert.equal(live.status, 200);
    assert.ok([null, "0"].includes(live.headers.get("content-length")));
    assert.equal((await live.arrayBuffer()).byteLength, 0);
    const partial = await mf.dispatchFetch(url, { headers: { range: "bytes=0-0" } });
    assert.equal(partial.status, 416);
    assert.equal(partial.headers.get("content-range"), "bytes */0");
  }
});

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

test("Miniflare workerd: signed-in HTTP Range, If-Range & x-graph-epoch forwarding on /try/graph/api and /try/store/saves (#27745)", async (t) => {
  const mf = await worker(t);
  const { actor, cookie } = await signIn(mf);

  // 1. Upload a 2-part graph blob and exercise signed-in native HTTP Range / If-Range headers.
  const chunkBytes = 1024;
  const totalSize = 2048;
  const payload = new Uint8Array(totalSize);
  for (let i = 0; i < totalSize; i++) payload[i] = (i * 17 + 5) & 255;

  const initRes = await (await ok(mf.dispatchFetch(api + "?upload=init", {
    method: "POST",
    headers: { origin, cookie, "content-type": "application/json", "x-graph-epoch": "1" },
    body: JSON.stringify({ totalSize, chunkBytes, expectedHash: digest(payload) }),
  }))).json();

  // Stale x-graph-epoch on signed-in GET ?upload=status and POST ?upload=part must fail closed 409.
  assert.equal(
    (await mf.dispatchFetch(`${api}?upload=status&id=${initRes.uploadId}`, {
      headers: { cookie, "x-graph-epoch": "999" },
    })).status,
    409,
  );
  assert.equal(
    (await mf.dispatchFetch(`${api}?upload=status&id=${initRes.uploadId}`, {
      headers: { cookie, "x-graph-epoch": "1".repeat(80) },
    })).status,
    409,
  );

  for (let part = 0; part < 2; part++) {
    const slice = payload.subarray(part * chunkBytes, (part + 1) * chunkBytes);
    await ok(mf.dispatchFetch(`${api}?upload=part&id=${initRes.uploadId}&part=${part}`, {
      method: "POST",
      headers: {
        origin,
        cookie,
        "content-type": "application/octet-stream",
        "content-length": String(slice.length),
        "x-graph-epoch": "1",
      },
      body: slice,
    }));
  }
  const done = await (await ok(mf.dispatchFetch(`${api}?upload=complete&id=${initRes.uploadId}`, {
    method: "POST",
    headers: { origin, cookie, "x-graph-epoch": "1" },
  }))).json();

  // Signed-in POST with mismatched x-graph-epoch must fail closed 409.
  const stalePost = await mf.dispatchFetch(api, {
    method: "POST",
    headers: { origin, cookie, "content-type": "application/json", "x-graph-epoch": "42" },
    body: JSON.stringify({ room: "chat", text: "stale epoch", nonce: crypto.randomUUID() }),
  });
  assert.equal(stalePost.status, 409);

  // Signed-in GET with native HTTP Range header crossing chunk boundary -> 206, no CORS wildcard.
  const signedRangeRes = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}`, {
    headers: { cookie, range: "bytes=1000-1047" },
  });
  assert.equal(signedRangeRes.status, 206);
  assert.equal(signedRangeRes.headers.has("access-control-allow-origin"), false);
  assert.equal(signedRangeRes.headers.get("content-range"), `bytes 1000-1047/${totalSize}`);
  const etag = signedRangeRes.headers.get("etag");
  assert.ok(etag && etag.startsWith('"') && etag.endsWith('"'));
  assert.deepEqual(new Uint8Array(await signedRangeRes.arrayBuffer()), payload.subarray(1000, 1048));

  // Signed-in GET with Range + matching If-Range -> 206.
  const matchIfRange = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}`, {
    headers: { cookie, range: "bytes=16-47", "if-range": etag },
  });
  assert.equal(matchIfRange.status, 206);
  assert.deepEqual(new Uint8Array(await matchIfRange.arrayBuffer()), payload.subarray(16, 48));

  // Signed-in GET with Range + stale If-Range -> full 200.
  const staleIfRange = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}`, {
    headers: { cookie, range: "bytes=16-47", "if-range": '"stale-etag"' },
  });
  assert.equal(staleIfRange.status, 200);
  assert.deepEqual(new Uint8Array(await staleIfRange.arrayBuffer()), payload);

  // Signed-in GET with out-of-bounds Range -> 416; oversized Range -> 400 fail closed.
  const oobSigned = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}`, {
    headers: { cookie, range: `bytes=${totalSize}-` },
  });
  assert.equal(oobSigned.status, 416);
  assert.equal(oobSigned.headers.get("content-range"), `bytes */${totalSize}`);
  const hugeRange = await mf.dispatchFetch(`${api}?blob=${encodeURIComponent(done.id)}`, {
    headers: { cookie, range: "bytes=0-" + "9".repeat(300) },
  });
  assert.equal(hugeRange.status, 400);

  // 2. Signed-in /try/store/saves with native HTTP Range & If-Range over POST, GET, and HEAD.
  const saveUrl = origin + savePath;
  const saveBytes = new Uint8Array(4096);
  for (let i = 0; i < saveBytes.length; i++) saveBytes[i] = (i * 13 + 3) & 255;
  const writeSave = await (await ok(mf.dispatchFetch(saveUrl, {
    method: "POST",
    body: saveBytes,
    headers: {
      origin,
      cookie,
      "content-type": "application/octet-stream",
      "x-id-save": enc({ owner: actor, kind: "flight", op: "write", name: "range-test", base: null }),
    },
  }))).json();
  const rev = writeSave.item.rev;
  const readCmd = enc({ owner: actor, kind: "flight", op: "read", name: "range-test", rev });

  // POST read with HTTP Range + matching If-Range -> 206.
  const postRange = await mf.dispatchFetch(saveUrl, {
    method: "POST",
    headers: {
      origin,
      cookie,
      "content-type": "application/octet-stream",
      "x-id-save": readCmd,
      range: "bytes=100-131",
      "if-range": `"${rev}"`,
    },
  });
  assert.equal(postRange.status, 206);
  assert.equal(postRange.headers.get("content-range"), `bytes 100-131/${saveBytes.length}`);
  assert.deepEqual(new Uint8Array(await postRange.arrayBuffer()), saveBytes.subarray(100, 132));

  // GET read via Sec-Fetch-Site: same-origin with HTTP Range + matching If-Range -> 206.
  const getRange = await mf.dispatchFetch(saveUrl, {
    method: "GET",
    headers: {
      cookie,
      "sec-fetch-site": "same-origin",
      "x-id-save": readCmd,
      range: "bytes=512-543",
      "if-range": `"${rev}"`,
    },
  });
  assert.equal(getRange.status, 206);
  assert.equal(getRange.headers.get("content-range"), `bytes 512-543/${saveBytes.length}`);
  assert.deepEqual(new Uint8Array(await getRange.arrayBuffer()), saveBytes.subarray(512, 544));

  // HEAD read via Sec-Fetch-Site: same-origin with HTTP Range -> 206 with empty body.
  const headRange = await mf.dispatchFetch(saveUrl, {
    method: "HEAD",
    headers: {
      cookie,
      "sec-fetch-site": "same-origin",
      "x-id-save": readCmd,
      range: "bytes=512-543",
    },
  });
  assert.equal(headRange.status, 206);
  assert.equal(headRange.headers.get("content-length"), "32");
  assert.equal((await headRange.arrayBuffer()).byteLength, 0);

  // GET read with stale If-Range -> full 200 representation.
  const saveStaleIfRange = await mf.dispatchFetch(saveUrl, {
    method: "GET",
    headers: {
      cookie,
      "sec-fetch-site": "same-origin",
      "x-id-save": readCmd,
      range: "bytes=0-15",
      "if-range": '"stale-rev"',
    },
  });
  assert.equal(saveStaleIfRange.status, 200);
  assert.deepEqual(new Uint8Array(await saveStaleIfRange.arrayBuffer()), saveBytes);
});

test("Miniflare workerd: ?upload=part bypasses 30/min chat cap while preserving 30/min anti-spam (#27745)", async (t) => {
  // Pin workerd's Date.now to a fixed minute window so minute-boundary rollover cannot affect the 429 check.
  const fixedNow = 1_766_100_000_000;
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  const options = {
    cf: {},
    workers: [{
      name: "launchpad",
      modules: [{ type: "ESModule", path: "public.mjs", contents: `Date.now = () => ${fixedNow};\n` + outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      d1Databases: { GRAPH: "graph-test" },
      r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  const { cookie } = await signIn(mf);

  // Upload 35 parts (>30/min legacy limit) in one window and complete cleanly.
  const partsCount = 35;
  const chunkBytes = 1024;
  const totalSize = partsCount * chunkBytes;
  const payload = new Uint8Array(totalSize);
  for (let i = 0; i < totalSize; i++) payload[i] = (i * 29 + (i >> 6)) & 255;

  const initRes = await (await ok(mf.dispatchFetch(api + "?upload=init", {
    method: "POST",
    headers: { origin, cookie, "content-type": "application/json" },
    body: JSON.stringify({ totalSize, chunkBytes, expectedHash: digest(payload) }),
  }))).json();

  for (let part = 0; part < partsCount; part++) {
    const slice = payload.subarray(part * chunkBytes, (part + 1) * chunkBytes);
    const res = await mf.dispatchFetch(`${api}?upload=part&id=${initRes.uploadId}&part=${part}`, {
      method: "POST",
      headers: {
        origin,
        cookie,
        "content-type": "application/octet-stream",
        "content-length": String(slice.length),
      },
      body: slice,
    });
    assert.equal(res.status, 200, `upload=part #${part} must not hit 30/min chat limit`);
  }

  const completed = await (await ok(mf.dispatchFetch(`${api}?upload=complete&id=${initRes.uploadId}`, {
    method: "POST",
    headers: { origin, cookie },
  }))).json();
  assert.equal(completed.chunkCount, partsCount);
  assert.equal(completed.byteLength, totalSize);

  // Start a second upload BEFORE exhausting the 30/min posting bucket (init=1, complete=2, second init=3).
  const secondInit = await (await ok(mf.dispatchFetch(api + "?upload=init", {
    method: "POST",
    headers: { origin, cookie, "content-type": "application/json" },
    body: JSON.stringify({ totalSize: chunkBytes, chunkBytes }),
  }))).json();

  // Remaining 27 ordinary chat posts succeed (3 + 27 = 30), then #31 hits 429 anti-spam.
  for (let i = 0; i < 27; i++) {
    const postRes = await mf.dispatchFetch(api, {
      method: "POST",
      headers: { origin, cookie, "content-type": "application/json" },
      body: JSON.stringify({ room: "chat", text: `quota-check-${i}`, nonce: crypto.randomUUID() }),
    });
    assert.equal(postRes.status, 200, `ordinary post #${i + 4} within 30/min should succeed`);
  }
  const throttledPost = await mf.dispatchFetch(api, {
    method: "POST",
    headers: { origin, cookie, "content-type": "application/json" },
    body: JSON.stringify({ room: "chat", text: "over-limit", nonce: crypto.randomUUID() }),
  });
  assert.equal(throttledPost.status, 429, "31st ordinary post in one minute must still return 429");

  // Even while the ordinary 30/min bucket is exhausted, ?upload=part in its own bucket still succeeds.
  const isolatedPart = await mf.dispatchFetch(`${api}?upload=part&id=${secondInit.uploadId}&part=0`, {
    method: "POST",
    headers: {
      origin,
      cookie,
      "content-type": "application/octet-stream",
      "content-length": String(chunkBytes),
    },
    body: payload.subarray(0, chunkBytes),
  });
  assert.equal(isolatedPart.status, 200, "upload=part quota bucket must stay isolated from ordinary posting bucket");
});

test("PublicLaunchpad.admitGraph enforces both ops/min and 4 GiB/min byte ceilings in isolated bucket (#27745)", async (t) => {
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  const dir = mkdtempSync(join(tmpdir(), "admit-graph-test-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, "public.mjs");
  writeFileSync(file, outputFiles[0].text, "utf8");
  const { PublicLaunchpad } = await import("file://" + file);

  const sqlite = new DatabaseSync(":memory:");
  const sql = {
    exec(query, ...params) {
      const stmt = sqlite.prepare(query);
      const rows = /^\s*(?:select|with)\b|\breturning\b/i.test(query) ? stmt.all(...params) : (stmt.run(...params), []);
      return { toArray: () => rows };
    },
  };
  const doInstance = new PublicLaunchpad({ storage: { sql } }, {});

  // Keep Date.now deterministic during admission sequences, then verify minute-window rollover separately.
  let nowMs = 1_766_100_000_000;
  const origDateNow = Date.now;
  Date.now = () => nowMs;
  t.after(() => { Date.now = origDateNow; });

  // Constants comfortably admit >=1 GiB at 256 KiB chunks (4,096 parts) and cap at 4 GiB/min.
  assert.ok(MAX_UPLOAD_PART_OPS_PER_MIN >= 4096);
  assert.equal(MAX_UPLOAD_PART_BYTES_PER_MIN, 4 * 1024 * 1024 * 1024);

  // Byte ceiling enforced: 512 x 8 MiB = 4 GiB admitted, 513th rejected.
  const chunk8m = 8 * MiB;
  for (let i = 0; i < 512; i++) {
    assert.equal(
      doInstance.admitGraph("upload-part:u-bytecap", MAX_UPLOAD_PART_OPS_PER_MIN, chunk8m, MAX_UPLOAD_PART_BYTES_PER_MIN),
      true,
    );
  }
  assert.equal(
    doInstance.admitGraph("upload-part:u-bytecap", MAX_UPLOAD_PART_OPS_PER_MIN, chunk8m, MAX_UPLOAD_PART_BYTES_PER_MIN),
    false,
  );

  // Op ceiling enforced even for 0-byte parts.
  for (let i = 0; i < 5; i++) {
    assert.equal(doInstance.admitGraph("upload-part:u-opcap", 5, 0, 1024), true);
  }
  assert.equal(doInstance.admitGraph("upload-part:u-opcap", 5, 0, 1024), false);

  // Invalid inputs fail closed without consuming quota.
  assert.equal(doInstance.admitGraph("upload-part:u-bad", 0, 0, 1024), false);
  assert.equal(doInstance.admitGraph("upload-part:u-bad", 10, -1, 1024), false);
  assert.equal(doInstance.admitGraph("upload-part:u-bad", 10, 2048, 1024), false);
  assert.equal(doInstance.admitGraph("upload-part:u-bad", 10, 1024, 1024), true);

  // graph_byte_limits and graph_limits stay completely independent.
  for (let i = 0; i < 30; i++) {
    assert.equal(doInstance.admitGraph("u-bytecap"), true);
  }
  assert.equal(doInstance.admitGraph("u-bytecap"), false);

  // Advancing to the next minute window resets both graph_byte_limits and graph_limits cleanly.
  nowMs += 60_000;
  assert.equal(
    doInstance.admitGraph("upload-part:u-bytecap", MAX_UPLOAD_PART_OPS_PER_MIN, chunk8m, MAX_UPLOAD_PART_BYTES_PER_MIN),
    true,
  );
  assert.equal(doInstance.admitGraph("u-bytecap"), true);
});

test("sub-chunk SHA-256 leaf verification bounds R2 range reads, fails closed 503 on bit-flip, and falls back for legacy chunks (#27756)", async (t) => {
  const mf = await worker(t);
  const d1 = await mf.getD1Database("GRAPH");
  const r2 = await mf.getR2Bucket("GRAPH_BLOBS");

  // 1. graph.mjs: 256 KiB chunked blob populates 32 KiB SHA-256 leaves; 40 B Range fetches only 32 KiB.
  const chunkBytes = 256 * 1024;
  const payload = new Uint8Array(chunkBytes);
  for (let i = 0; i < payload.length; i++) payload[i] = (i * 43 + (i >> 8)) & 255;

  const r2GetCalls = [];
  const spyR2 = {
    put: (k, v, o) => r2.put(k, v, o),
    head: (k) => r2.head(k),
    delete: (k) => r2.delete(k),
    async get(k, o) {
      r2GetCalls.push({ key: k, range: o?.range ?? null });
      return r2.get(k, o);
    },
  };

  const { getGraphBlobRange, VERIFY_LEAF_BYTES } = await import("../src/graph.mjs");
  const put = await putLargeGraphBlob(d1, spyR2, payload, { chunkBytes, multipart: false });
  const verifyRow = await d1.prepare("SELECT size, sha256, leaf_bytes, length(leaf_hashes) AS lh_len FROM blob_chunk_verify WHERE chunk_hash = ?")
    .bind(digest(payload)).first();
  assert.equal(verifyRow.size, chunkBytes);
  assert.equal(verifyRow.leaf_bytes, VERIFY_LEAF_BYTES);
  assert.equal(verifyRow.lh_len, (chunkBytes / VERIFY_LEAF_BYTES) * 64);

  // 40 B range inside leaf #3 (offset 3*32KiB + 100) must issue a single 32 KiB R2 range read.
  r2GetCalls.length = 0;
  const off = 3 * VERIFY_LEAF_BYTES + 100;
  const ranged = await getGraphBlobRange(d1, spyR2, put.id, { rangeHeader: `bytes=${off}-${off + 39}` });
  const got = new Uint8Array(await new Response(ranged.stream).arrayBuffer());
  assert.deepEqual(got, payload.subarray(off, off + 40));
  assert.equal(r2GetCalls.length, 1);
  assert.deepEqual(r2GetCalls[0].range, { offset: 3 * VERIFY_LEAF_BYTES, length: VERIFY_LEAF_BYTES });

  // Corrupt 1 byte inside leaf #3 -> fail closed 503 on range read AND full read!
  const chunkKey = "public/v1/" + digest(payload);
  const bad = payload.slice();
  bad[off + 5] ^= 0xff;
  await r2.put(chunkKey, bad);
  await assert.rejects(
    () => getGraphBlobRange(d1, spyR2, put.id, { rangeHeader: `bytes=${off}-${off + 39}` }),
    (err) => err?.status === 503,
  );
  await assert.rejects(
    () => getGraphBlobRange(d1, spyR2, put.id),
    (err) => err?.status === 503,
  );

  // Restore intact chunk and delete blob_chunk_verify row -> legacy BLAKE3 fallback still succeeds & catches bit-flip.
  await r2.put(chunkKey, payload);
  await d1.prepare("DELETE FROM blob_chunk_verify WHERE chunk_hash = ?").bind(digest(payload)).run();
  const legacyRange = await getGraphBlobRange(d1, spyR2, put.id, { rangeHeader: `bytes=${off}-${off + 39}` });
  assert.deepEqual(new Uint8Array(await new Response(legacyRange.stream).arrayBuffer()), payload.subarray(off, off + 40));
  await r2.put(chunkKey, bad);
  await assert.rejects(
    () => getGraphBlobRange(d1, spyR2, put.id, { rangeHeader: `bytes=${off}-${off + 39}` }),
    (err) => err?.status === 503,
  );
  await r2.put(chunkKey, payload);

  // 2. save-objects.mjs: 256 KiB chunked save populates 64 KiB SHA-256 leaves; 40 B Range fetches only 64 KiB.
  const { serveSaves, VERIFY_LEAF_BYTES: SAVE_LEAF_BYTES } = await import("../src/save-objects.mjs");
  const sqlite = new DatabaseSync(":memory:");
  const sql = {
    exec(query, ...params) {
      const stmt = sqlite.prepare(query);
      const rows = /^\s*(?:select|with)\b|\breturning\b/i.test(query) ? stmt.all(...params) : (stmt.run(...params), []);
      return { toArray: () => rows };
    },
  };
  let marker = null;
  let alarm = null;
  const storage = {
    sql,
    transactionSync: (fn) => fn(),
    put: async (_k, v) => { marker = v; },
    get: async () => marker,
    getAlarm: async () => alarm,
    setAlarm: async (ts) => { alarm = ts; },
    deleteAlarm: async () => { alarm = null; },
  };
  const owner = "u-" + "c".repeat(64);
  const state = { id: "private-saves-v1-" + owner, storage };
  // One object stands in for the owner's saves, as for owners placed before
  // sharding (#27758), so record that placement before the first request.
  storage.sql.exec("CREATE TABLE IF NOT EXISTS save_placement (slot INTEGER PRIMARY KEY, mode TEXT NOT NULL)");
  storage.sql.exec("INSERT OR REPLACE INTO save_placement VALUES(1,'legacy')");
  const saveR2Calls = [];
  const saveR2Map = new Map();
  const saveR2 = {
    async put(k, v) {
      const bytes = v instanceof Uint8Array ? v.slice() : new Uint8Array(await new Response(v).arrayBuffer());
      saveR2Map.set(k, bytes);
      const shaBuf = createHash("sha256").update(bytes).digest();
      return { key: k, size: bytes.byteLength, checksums: { sha256: shaBuf.buffer } };
    },
    async get(k, o) {
      saveR2Calls.push({ key: k, range: o?.range ?? null });
      const full = saveR2Map.get(k);
      if (!full) return null;
      const slice = o?.range ? full.subarray(o.range.offset, o.range.offset + o.range.length) : full;
      return { size: full.byteLength, body: new Response(slice).body, arrayBuffer: async () => slice.slice().buffer };
    },
    async delete(k) { saveR2Map.delete(k); },
  };
  const store = {
    idFromName: (n) => n,
    get: () => ({ fetch: (u, init) => serveSaves(state, store, new Request(u, { ...init, duplex: "half" }), saveR2) }),
  };
  const sendSave = (cmd, body = null) => routeSaves(new Request(origin + savePath, {
    method: "POST",
    body,
    headers: {
      origin,
      "content-type": "application/octet-stream",
      "content-length": String(body ? body.byteLength : 0),
      "x-id-save": enc({ owner, kind: "flight", ...cmd }),
    },
  }), store, { id: owner, guest: false });

  const saveHash = sha256Hex(payload);
  const sInit = await (await ok(sendSave({
    op: "upload_init", name: "leaf-verify", base: null, totalSize: chunkBytes, chunkBytes, hash: saveHash,
  }))).json();
  await ok(sendSave({ op: "upload_part", uploadId: sInit.uploadId, idx: 0, hash: saveHash }, payload));
  const sCommit = await (await ok(sendSave({
    op: "upload_commit", uploadId: sInit.uploadId, name: "leaf-verify", base: null,
  }))).json();

  assert.equal(sqlite.prepare("SELECT count(*) n FROM save_chunk_leaves").get().n, 1);

  // 40 B Range read inside leaf #2 (offset 2*64KiB + 77) must request ONLY a 64 KiB R2 slice.
  saveR2Calls.length = 0;
  const sOff = 2 * SAVE_LEAF_BYTES + 77;
  const sRangeRes = await sendSave({ op: "read", name: "leaf-verify", rev: sCommit.item.rev, range: `bytes=${sOff}-${sOff + 39}` });
  assert.equal(sRangeRes.status, 206);
  assert.deepEqual(new Uint8Array(await sRangeRes.arrayBuffer()), payload.subarray(sOff, sOff + 40));
  assert.equal(saveR2Calls.length, 1);
  assert.deepEqual(saveR2Calls[0].range, { offset: 2 * SAVE_LEAF_BYTES, length: SAVE_LEAF_BYTES });

  // Corrupt 1 byte inside leaf #2 in R2 -> fail closed 503!
  const [savedChunkKey] = [...saveR2Map.keys()];
  const badSave = saveR2Map.get(savedChunkKey).slice();
  badSave[sOff + 3] ^= 0xff;
  saveR2Map.set(savedChunkKey, badSave);
  const corruptRes = await sendSave({ op: "read", name: "leaf-verify", rev: sCommit.item.rev, range: `bytes=${sOff}-${sOff + 39}` });
  assert.equal(corruptRes.status, 503);

  // Removing the save reclaims save_chunk_leaves cleanly (zero leaked rows).
  await ok(sendSave({ op: "remove", name: "leaf-verify", base: sCommit.item.rev }));
  assert.equal(sqlite.prepare("SELECT count(*) n FROM save_chunk_leaves").get().n, 0);
});


