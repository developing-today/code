import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { inventory, fetchPinned, frameOutcome, isolated, measure, outputPath, withWasm4Fuel } from "./vendored-probe.mjs";
import index from "../../../id-explorer/src/vendored-cartridges.json" with { type: "json" };

test("CLI accepts one output path only (oracle: #3352 operator contract)", () => {
  assert.equal(outputPath(["./report.json"]), "./report.json");
  for (const args of [[], [""], ["--typo"], ["--out=x"], ["report.json", "extra"]]) {
    assert.throws(() => outputPath(args), (err) => err.message.includes(JSON.stringify(args)));
  }
});

test("inventory reconciles every system and approved pin, without launching source files", async () => {
  const rows = inventory();
  assert.equal(rows.length, index.totalCartridges);
  assert.equal(new Set(rows.map((r) => r.systemId)).size, 25);
  assert.ok(rows.filter((r) => r.format).length >= 883);
  assert.ok(rows.filter((r) => r.required).length >= 94);
  for (const ext of [".sh", ".c", ".ts", ".asm", ""]) {
    const row = rows.find((r) => r.ext === ext);
    assert.equal((await measure(row)).status, "unsupported_format");
  }
});

test("inventory refuses duplicate IDs, inconsistent data and moving revisions", () => {
  const mutate = (change) => {
    const data = structuredClone(index);
    change(data.cartridges[0], data.cartridges[1]);
    assert.throws(() => inventory(data), /Invalid|Unpinned/);
  };
  mutate((a, b) => { a.cartridgeId = b.cartridgeId; });
  mutate((a) => { a.sha256 = "missing"; });
  mutate((a) => { a.vendorRevision = "0".repeat(40); });
  mutate((a) => { a.upstreamUrl = a.upstreamUrl.replace(a.upstreamRevision, "main"); });
  mutate((a) => { a.relPath = "other.ch8"; });
});

test("verify bytes before use, refuse redirects and never hide a mirror hash mismatch", async () => {
  const bytes = Uint8Array.of(1, 2, 3);
  const row = { primary: "mirror", upstream: "original", sha256: createHash("sha256").update(bytes).digest("hex") };
  const calls = [];
  const r = await fetchPinned(row, async (url, opts) => {
    calls.push([url, opts.redirect]);
    return url === "mirror" ? new Response(null, { status: 404 }) : new Response(bytes);
  });
  assert.equal(r.fallback, true);
  assert.deepEqual(calls, [["mirror", "error"], ["original", "error"]]);
  calls.length = 0;
  await assert.rejects(fetchPinned(row, async (url) => {
    calls.push(url);
    return new Response("corrupt");
  }), /digest_mismatch/);
  assert.deepEqual(calls, ["mirror"]);
});

test("skips, incomplete cycles, faults and halted frames never count as execution", () => {
  for (const mask of [{ ok: false }, { frameCount: 0 }, { paused: true }, { skipped: true },
    { ran: false }, { completed: false }, { error: "fuel" }, { halted: true }, { records: { halted: true } }]) {
    assert.equal(frameOutcome({ ok: true, frameCount: 1, ...mask }).status, "stopped");
  }
});

test("real adapter and pinned WASM core run a CHIP-8 frame inside a fresh bounded worker", async () => {
  const bytes = await readFile(new URL("../../apps/chip8/fixtures/base_smoke.ch8", import.meta.url));
  const input = { bytes, systemId: "chip8", profileId: "chip8", cartridgeId: "chip8/base-smoke" };
  assert.deepEqual(await isolated(input), { status: "executed", frameCount: 1 });
  assert.equal((await isolated({ ...input, bytes: new Uint8Array() })).status, "rejected");
  assert.deepEqual(await isolated(input, 1), { status: "error", code: "timeout" });
});

test("an over-cap ROM is incompatible only when the machine enforces that limit", async () => {
  const row = inventory().find((r) => r.systemId === "vircon32" && r.format);
  const request = async () => new Response(null, { headers: { "content-length": String(33 << 20) } });
  const rejected = await measure(row, request);
  assert.equal(rejected.status, "oversized");
  assert.equal(rejected.verified, false);
  assert.ok(rejected.overBytes > rejected.maxRomBytes);
  const unknown = await measure({ ...row, maxRomBytes: 64 << 20 }, request);
  assert.equal(unknown.status, "error");
});

test("WASM-4 evidence charges the correct phase and refuses unmeasured exhaustion", async () => {
  const refused = { status: "rejected", code: "fuel_exhausted" };
  for (const fuelUsed of [null, undefined, -1, 0, 999999, 1000001]) {
    assert.equal(withWasm4Fuel(refused, { ok: false, fuelUsed }).status, "error");
  }
  const start = withWasm4Fuel(refused, { ok: false, fuelUsed: 1000000 });
  assert.equal(start.stage, "load");
  assert.equal(start.fuelUsed, start.fuelLimit);
  const update = withWasm4Fuel({ status: "stopped", code: "fuel_exhausted" },
    { ok: true, fuelUsed: 57 }, { fuelUsed: 1000000 });
  assert.equal(update.stage, "update");
  assert.equal(update.startFuelUsed, 57);
  assert.equal(update.fuelUsed, update.fuelLimit);
  const bytes = await readFile(new URL("../../../id-explorer/platforms/fixtures/wasm4/beacon.wasm", import.meta.url));
  const row = await isolated({ systemId: "wasm4", bytes, cartridgeId: "wasm4/beacon" });
  assert.equal(row.status, "executed");
  assert.ok(row.fuelUsed > 0 && row.fuelUsed < row.fuelLimit);
});
