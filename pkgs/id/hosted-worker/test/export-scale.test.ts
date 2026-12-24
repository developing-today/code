// Scale, bounded-concurrency, wire-serialization, and stats tests for export.ts
// (Refs #2852, Refs #13157, Refs #15538, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import { bytesToHex, importIdKey } from "../src/ed25519.ts";
import { signEvent } from "../src/event.ts";
import type { HeldEvent } from "../src/bridge-store.ts";
import {
  exportSetsStats,
  exportSetsToWire,
  produceExportSets,
} from "../src/export.ts";

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return bytesToHex(new Uint8Array(digest));
}

async function buildHeldChain(count: number): Promise<HeldEvent[]> {
  const key = await importIdKey(new Uint8Array(32).fill(11));
  const out: HeldEvent[] = [];
  let backlink: Uint8Array | null = null;
  for (let seq = 0; seq < count; seq++) {
    const signed = await signEvent(key, {
      seq,
      backlink,
      kind: "message",
      body: new TextEncoder().encode(`payload-${seq}`),
    });
    backlink = signed.idBytes;
    out.push({
      id: signed.idHex,
      author: signed.authorHex,
      seq,
      bytes: signed.envelopeBytes,
    });
  }
  return out;
}

test("produceExportSets produces identical canonical digests across eventConcurrency settings", async () => {
  const events = await buildHeldChain(120);
  const serial = await produceExportSets(events, [], async () => null, { eventConcurrency: 1 });
  const medium = await produceExportSets(events, [], async () => null, { eventConcurrency: 4 });
  const wide = await produceExportSets(events, [], async () => null, { eventConcurrency: 32 });

  assert.equal(serial.object_count, 120);
  assert.equal(medium.objects_digest, serial.objects_digest);
  assert.equal(wide.objects_digest, serial.objects_digest);
  assert.deepEqual(
    medium.objects.map((o) => o.hash),
    serial.objects.map((o) => o.hash),
  );
});

test("produceExportSets enforces bounded blob fetch concurrency and deduplicates refs", async () => {
  const blobs = new Map<string, Uint8Array>();
  const refs: { hash: string }[] = [];
  for (let i = 0; i < 24; i++) {
    const data = new Uint8Array(128).fill(i);
    const hash = await sha256Hex(data);
    blobs.set(hash, data);
    refs.push({ hash });
    // Push duplicate to verify deduplication.
    refs.push({ hash });
  }

  let active = 0;
  let peak = 0;
  let fetches = 0;
  const sets = await produceExportSets(
    [],
    refs,
    async (hash) => {
      active += 1;
      fetches += 1;
      if (active > peak) peak = active;
      await new Promise((r) => setTimeout(r, 2));
      active -= 1;
      return blobs.get(hash) ?? null;
    },
    { concurrency: 4 },
  );

  assert.equal(fetches, 24);
  assert.ok(peak <= 4, `expected peak concurrency <= 4, got ${peak}`);
  assert.equal(sets.blob_count, 0);
});

test("exportSetsToWire and exportSetsStats preserve exact bytes and totals", async () => {
  const events = await buildHeldChain(16);
  const sets = await produceExportSets(events, [], async () => null, { eventConcurrency: 4 });
  const wire = exportSetsToWire(sets);

  assert.equal(wire.object_count, 16);
  assert.equal(wire.objects.length, 16);
  for (let i = 0; i < sets.objects.length; i++) {
    assert.deepEqual(wire.objects[i]!.bytes, Array.from(sets.objects[i]!.bytes));
  }

  const stats = exportSetsStats(sets);
  const expectedObjBytes = sets.objects.reduce((acc, o) => acc + o.bytes.byteLength, 0);
  assert.deepEqual(stats, {
    objectCount: 16,
    blobCount: 0,
    totalObjectBytes: expectedObjBytes,
    totalBlobBytes: 0,
    totalBytes: expectedObjBytes,
  });
});
