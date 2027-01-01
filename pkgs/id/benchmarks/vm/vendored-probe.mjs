// Usage: node vendored-probe.mjs OUTPUT.json
// #3352: reject flags and extra paths before any download or write.
// Inventory the entire vendored index. Fetch only the registered cartridge
// formats. Guest bytes enter an adapter as data, never a host loader or shell.
import { createHash } from "node:crypto";
import { writeFile } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { isMainThread, parentPort, Worker, workerData } from "node:worker_threads";
import { defaultRegistry, BUILTIN_SYSTEMS } from "../../../id-explorer/platforms/system-registry.mjs";
import { deriveCommitPinnedRawUrl, stepSingleFrame } from "../../../id-explorer/system/system.mjs";
import { createVmAdapter, GUEST_WASM_SYSTEMS, resolveVmCoreModule } from "../../../id-explorer/src/vm-score-verifier.mjs";
import index from "../../../id-explorer/src/vendored-cartridges.json" with { type: "json" };
import archive from "../../apps/chip8/cartridges/manifest.json" with { type: "json" };

const cap = 32 * 1024 * 1024;
const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");
const approved = new Set(archive.cartridges.map((c) => c.profileId + "/" + c.sha256));

export function inventory(data = index) {
  const ids = new Set();
  const counts = new Map(BUILTIN_SYSTEMS.map(({ systemId }) => [systemId, 0]));
  const rows = data.cartridges.map((entry) => {
    const { cartridgeId, systemId, sha256, ext, relPath, mirrored, licenseState } = entry;
    const descriptor = defaultRegistry.get(systemId);
    if (!descriptor || !cartridgeId?.startsWith(systemId + "/") || ids.has(cartridgeId)
        || !/^[0-9a-f]{64}$/.test(sha256) || !["declared", "verified"].includes(licenseState)
        || !relPath.toLowerCase().endsWith(ext) || typeof mirrored !== "boolean") {
      throw Error("Invalid or duplicate vendored cartridge " + cartridgeId);
    }
    ids.add(cartridgeId);
    counts.set(systemId, counts.get(systemId) + 1);
    const url = (source) => {
      const revision = entry[source + "Revision"];
      const raw = deriveCommitPinnedRawUrl(entry[source + "Url"]);
      if (!raw || !/^[0-9a-f]{40}$/.test(revision)
          || decodeURIComponent(new URL(raw).pathname.split("/").slice(3).join("/")) !== revision + "/" + relPath) {
        throw Error("Unpinned or inconsistent " + source + " path for " + cartridgeId);
      }
      return raw;
    };
    const upstream = url("upstream");
    const primary = mirrored ? url("vendor") : upstream;
    const required = approved.has(systemId + "/" + sha256) || entry.sourceId.startsWith("first-party-");
    return { cartridgeId, systemId, sha256, ext, primary, upstream, required,
      format: descriptor.extensions.includes(ext), profileId: descriptor.profileId,
      maxRomBytes: descriptor.limits.maxRomBytes };
  });
  if (rows.length !== data.totalCartridges || counts.size !== data.vmCount
      || [...counts].some(([id, n]) => n === 0 || n !== data.countsBySystem[id])) {
    throw Error("Vendored inventory count mismatch");
  }
  const keys = new Set(rows.map((r) => r.systemId + "/" + r.sha256));
  if (approved.size !== 76 || [...approved].some((key) => !keys.has(key))) {
    throw Error("Incomplete approved CHIP-8 profile coverage");
  }
  return rows;
}

export async function fetchPinned({ primary, upstream, sha256 }, request = fetch) {
  for (const url of new Set([primary, upstream])) {
    for (let attempt = 0; attempt < 3; attempt++) {
      let bytes;
      try {
        const res = await request(url, { redirect: "error", signal: AbortSignal.timeout(15000) });
        if (!res.ok) {
          await res.body?.cancel();
          if (res.status === 404) break;
          throw Error("http_" + res.status);
        }
        if (Number(res.headers.get("content-length")) > cap) {
          await res.body?.cancel();
          throw RangeError("size_limit");
        }
        const blocks = [];
        let size = 0;
        for await (const block of res.body) {
          size += block.length;
          if (size > cap) throw RangeError("size_limit");
          blocks.push(block);
        }
        bytes = Buffer.concat(blocks);
      } catch (e) {
        if (e instanceof RangeError) throw e;
        if (attempt < 2) await delay(500 * 2 ** attempt);
        continue;
      }
      // Never paper over corrupt content by trying another origin.
      if (digest(bytes) !== sha256) throw Error("digest_mismatch");
      return { bytes, fallback: url !== primary };
    }
  }
  throw Error("unavailable");
}

export function frameOutcome(frame) {
  if (frame?.ok !== true || frame.error || frame.completed === false || frame.ran === false
      || frame.halted || frame.records?.halted || frame.paused || frame.skipped
      || !Number.isInteger(frame.frameCount) || frame.frameCount < 1) {
    return { status: "stopped", code: frame?.code || frame?.error || "no_complete_frame" };
  }
  return { status: "executed", frameCount: frame.frameCount };
}

// WASM-4 meters start and update independently. Preserve both readings,
// including a rejected start, so budget exhaustion is distinguishable
// from a module validation error or a successful frame.
export function withWasm4Fuel(outcome, loaded, frame) {
  const fuelLimit = defaultRegistry.get("wasm4").limits.maxFuelPerFrame;
  const stage = loaded.ok ? "update" : "load";
  const fuelUsed = (loaded.ok ? frame : loaded)?.fuelUsed;
  const startFuelUsed = loaded.fuelUsed;
  const valid = (value) => Number.isSafeInteger(value) && value >= 0 && value <= fuelLimit;
  if (!valid(startFuelUsed) || !valid(fuelUsed) ||
      (outcome.code === "fuel_exhausted" && fuelUsed !== fuelLimit)) {
    return { status: "error", code: "invalid_fuel_reading", stage };
  }
  return { ...outcome, stage, fuelLimit, startFuelUsed, fuelUsed };
}

async function execute({ systemId, cartridgeId, profileId, bytes }) {
  const core = GUEST_WASM_SYSTEMS.includes(systemId) ? { ok: true } : await resolveVmCoreModule(systemId);
  if (!core.ok) return { status: "error", code: core.status };
  const init = await createVmAdapter(systemId, core.module);
  if (!init.ok) return { status: "error", code: init.status };
  const { adapter } = init;
  const meta = { cartId: cartridgeId, profileId };
  const verified = adapter.validate(bytes, meta);
  if (!verified?.ok) return { status: "rejected", stage: "validate", code: verified?.code || "invalid" };
  const loaded = await adapter.load(bytes, meta);
  if (!loaded?.ok) {
    const outcome = { status: "rejected", stage: "load", code: loaded?.code || "load_failed" };
    return systemId === "wasm4" && loaded?.code === "fuel_exhausted"
      ? withWasm4Fuel(outcome, loaded) : outcome;
  }
  adapter.resume?.();
  const frame = stepSingleFrame(adapter);
  const outcome = frameOutcome(frame);
  return systemId === "wasm4" ? withWasm4Fuel(outcome, loaded, frame) : outcome;
}

export function isolated(input, timeoutMs = 6000) {
  return new Promise((resolve) => {
    const w = new Worker(new URL(import.meta.url), {
      workerData: input, env: {}, execArgv: [], resourceLimits: { maxOldGenerationSizeMb: 192 },
    });
    const timer = setTimeout(() => finish({ status: "error", code: "timeout" }), timeoutMs);
    function finish(result) {
      clearTimeout(timer);
      w.removeAllListeners();
      void w.terminate();
      resolve(result);
    }
    w.once("message", finish);
    w.once("error", () => finish({ status: "error", code: "worker_exception" }));
    w.once("exit", () => finish({ status: "error", code: "worker_exit" }));
  });
}

export async function measure(row, request = fetch) {
  const { cartridgeId, systemId, profileId, sha256, required, ext } = row;
  const meta = { systemId, cartridgeId, profileId, sha256, required, ext };
  if (!row.format) return { ...meta, status: "unsupported_format" };
  try {
    const { bytes, fallback } = await fetchPinned(row, request);
    return { ...meta, fallback, bytes: bytes.length, ...await isolated({ systemId, profileId, cartridgeId, bytes }) };
  } catch (e) {
    // The actual machine's declared maximum must rule out this size.
    // No integrity or execution verdict is possible without the full body.
    if (e instanceof RangeError && e.message === "size_limit" && row.maxRomBytes <= cap) {
      return { ...meta, status: "oversized", code: "rom_too_large", verified: false,
        maxRomBytes: row.maxRomBytes, overBytes: cap };
    }
    return { ...meta, status: "error", code: e.message };
  }
}

async function run(out) {
  const rows = inventory();
  const results = [];
  let next = 0;
  async function consume() {
    while (next < rows.length) {
      const i = next++;
      results[i] = await measure(rows[i]);
    }
  }
  await Promise.all(Array.from({ length: 4 }, consume));
  const bySystem = {};
  for (const row of results) {
    const counts = bySystem[row.systemId] ??= {};
    counts[row.status] = (counts[row.status] ?? 0) + 1;
    if (row.fallback) counts.upstreamFallback = (counts.upstreamFallback ?? 0) + 1;
  }
  const failures = results.filter((r) => r.status === "error" || (r.required && r.status !== "executed"));
  const executed = results.filter((r) => r.status === "executed").length;
  const report = { schema: "id.vendored-probe/v1", total: results.length, executed,
    required: results.filter((r) => r.required).length, failures: failures.length, bySystem, results };
  await writeFile(out, JSON.stringify(report, null, 2) + "\n");
  console.table(bySystem);
  console.log("Completed a frame for %d/%d entries. Required %d. Gate failures %d.",
    executed, results.length, report.required, failures.length);
  for (const r of failures.slice(0, 30)) console.error(r.cartridgeId, r.status, r.code);
  if (failures.length) process.exitCode = 1;
}

export function outputPath(args) {
  if (args.length !== 1 || !args[0] || args[0].startsWith("-")) {
    throw new Error("Unexpected arguments " + JSON.stringify(args) + "\nUsage: node vendored-probe.mjs OUTPUT.json");
  }
  return args[0];
}

if (!isMainThread) {
  parentPort.postMessage(await execute(workerData));
} else if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  let out;
  try {
    out = outputPath(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exit(2);
  }
  await run(out);
}
