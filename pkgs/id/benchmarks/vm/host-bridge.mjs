/**
 * Host-bridge-backed benchmark workloads (#32784 caveat 2, refs #31724/#31893).
 *
 * The CHIP-8 family adapters (`chip8`, `superchip`, `xochip`) never emulate
 * opcodes in JS: they fail closed with `missing_vm_host` unless bound to a real
 * Game.roc VM host bridge (`dispatch`/`records`/`snapshot`/`restore`). The
 * generic `--adapter` bench path constructs the adapter with no host, so those
 * systems were unmeasurable. This module supplies the missing piece:
 *
 *   - `createStdioVmHost(binary)` — a *synchronous* host bridge over the real
 *     compiled `pkgs/id/apps/chip8/stdio/chip8-stdio` Roc binary (Game.roc VM).
 *     Synchronous because the adapter host contract is synchronous; this is
 *     done with two FIFOs + blocking fd reads/writes (Linux/macOS).
 *   - `getHostBridgeWorkloads()` — Contract #5 workloads that drive the real
 *     adapter (`adapters/chip8.mjs`) through that bridge.
 *
 * Every number comes from performance.now() around real adapter calls; the
 * final digest is the sha256 of the real VM snapshot envelope. Nothing is
 * hardcoded. Timings include the stdio line round-trip (documented in the
 * evidence README), i.e. they measure "Game.roc VM via stdio host bridge",
 * not an in-process VM.
 */

import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath, pathToFileURL } from "node:url";
import { generateInputStream, sha256Hex } from "./workloads.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const PKGS_DIR = path.resolve(HERE, "..", "..", "..");
export const CHIP8_STDIO_BINARY_DEFAULT = path.join(
  PKGS_DIR,
  "id/apps/chip8/stdio/chip8-stdio",
);
const ADAPTER_PATH = path.join(PKGS_DIR, "id-explorer/platforms/adapters/chip8.mjs");
const FIXTURES_DIR = path.join(PKGS_DIR, "id-explorer/platforms/fixtures/chip8");

export const HOST_BRIDGE_SEED = 0x43483850;

export class HostBridgeUnavailableError extends Error {}

export function resolveChip8StdioBinary(env = process.env) {
  const bin = env.CHIP8_STDIO_BINARY || CHIP8_STDIO_BINARY_DEFAULT;
  if (!fs.existsSync(bin)) {
    throw new HostBridgeUnavailableError(
      `chip8-stdio binary not found at ${bin}; build it with ` +
        "`bash pkgs/id/apps/chip8/stdio/build.sh` (needs roc) or set CHIP8_STDIO_BINARY",
    );
  }
  return bin;
}

function readLineSync(fd) {
  const chunks = [];
  const buf = Buffer.allocUnsafe(65536);
  for (;;) {
    const n = fs.readSync(fd, buf, 0, buf.length, null);
    if (n === 0) throw new Error("chip8-stdio closed its output unexpectedly");
    const nl = buf.indexOf(0x0a, 0);
    if (nl >= 0 && nl < n) {
      chunks.push(Buffer.from(buf.subarray(0, nl)));
      break;
    }
    chunks.push(Buffer.from(buf.subarray(0, n)));
  }
  return Buffer.concat(chunks).toString("utf8").replace(/\r$/, "");
}

/**
 * Synchronous Game.roc VM host bridge over the compiled chip8-stdio binary.
 * Protocol: one request line -> exactly one reply line.
 */
export function createStdioVmHost(binary, { executionTier = "roc-stdio" } = {}) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "vmbench-host-"));
  const inPath = path.join(dir, "in");
  const outPath = path.join(dir, "out");
  execFileSync("mkfifo", [inPath, outPath]);
  // O_RDWR on a FIFO never blocks on open and avoids EOF if a peer closes.
  const inFd = fs.openSync(inPath, fs.constants.O_RDWR);
  const outFd = fs.openSync(outPath, fs.constants.O_RDWR);
  const child = spawn(binary, [], { stdio: [inFd, outFd, "ignore"] });
  let closed = false;
  let spawnError = null;
  child.on("error", (e) => {
    spawnError = e;
  });

  function send(line) {
    if (closed) throw new Error("chip8-stdio host already closed");
    if (spawnError) throw spawnError;
    fs.writeSync(inFd, `${line}\n`);
    return readLineSync(outFd);
  }

  const banner = readLineSync(outFd);
  if (!banner.startsWith("READY chip8")) {
    try {
      child.kill("SIGKILL");
    } catch {}
    throw new Error(`unexpected chip8-stdio banner: ${JSON.stringify(banner)}`);
  }

  return {
    executionTier,
    banner,
    dispatch(cmd) {
      return send(typeof cmd === "string" ? cmd : JSON.stringify(cmd));
    },
    records() {
      return send("records");
    },
    snapshot() {
      return send("snapshot");
    },
    restore(snapshotJson) {
      const reply = send(`restore ${snapshotJson}`);
      if (reply.startsWith("ERR ")) {
        throw new Error(`chip8-stdio restore refused: ${reply}`);
      }
      return reply;
    },
    close() {
      if (closed) return;
      try {
        fs.writeSync(inFd, "quit\n");
        readLineSync(outFd);
      } catch {}
      closed = true;
      try {
        child.kill("SIGKILL");
      } catch {}
      for (const fd of [inFd, outFd]) {
        try {
          fs.closeSync(fd);
        } catch {}
      }
      fs.rmSync(dir, { recursive: true, force: true });
    },
  };
}

const PROFILES = Object.freeze([
  { systemId: "chip8", profileId: "chip8", rom: "base_smoke.ch8", budgetClass: "60hz" },
  { systemId: "superchip", profileId: "superchip", rom: "schip_hires_bench.ch8", budgetClass: "60hz" },
  { systemId: "xochip", profileId: "xochip", rom: "xochip_dualplane_smoke.ch8", budgetClass: "60hz" },
]);

function keysForInput(bits) {
  // One hex key held per frame, chosen by the deterministic input stream.
  const keys = new Array(16).fill(false);
  keys[bits & 0x0f] = true;
  return { keys };
}

async function loadAdapterFactory() {
  const mod = await import(pathToFileURL(ADAPTER_PATH).href);
  return mod.createChip8Adapter;
}

function buildHostWorkload(spec, binary, createChip8Adapter) {
  const romPath = path.join(FIXTURES_DIR, spec.rom);
  const fixtureBytes = new Uint8Array(fs.readFileSync(romPath));
  const fixtureDigest = sha256Hex(fixtureBytes);
  return {
    id: `${spec.systemId}-roc-host`,
    systemId: spec.systemId,
    // Descriptor systemId is always "chip8" (taxonomy #32083); the profile
    // selects chip8 / superchip / xochip. Keep id.vm-save/v1 keys untouched.
    profileId: spec.profileId,
    runtimeName: "game-roc-stdio-host",
    runtimeVersion: "chip8-stdio",
    buildId: `chip8-stdio-sha256:${sha256Hex(fs.readFileSync(binary)).slice(7, 19)}`,
    budgetClass: spec.budgetClass,
    requiresTypedFramebuffer: false,
    seed: HOST_BRIDGE_SEED,
    fixtureBytes,
    fixtureDigest,
    guestHash: fixtureDigest,
    async runIteration(_seed, inputs) {
      const tLaunchStart = performance.now();
      const host = createStdioVmHost(binary);
      try {
        const adapter = createChip8Adapter({ host, profileId: spec.profileId });
        const loadMeta = { profileId: spec.profileId, cartId: `bench/${spec.profileId}` };
        const tValStart = performance.now();
        const val = adapter.validate(fixtureBytes, loadMeta);
        const validateMs = performance.now() - tValStart;
        if (!val.ok) throw new Error(`adapter validate failed: ${val.code} ${val.reason}`);
        const loadRes = adapter.load(fixtureBytes, loadMeta);
        if (!loadRes.ok) throw new Error(`adapter load failed: ${loadRes.code} ${loadRes.reason}`);
        const resumeRes = adapter.resume();
        if (!resumeRes.ok) throw new Error(`adapter resume failed: ${resumeRes.code} ${resumeRes.reason}`);
        const coldLaunchMs = performance.now() - tLaunchStart;

        const frameTimes = [];
        const guestTimes = [];
        let guestTotal = 0;
        let abiTotal = 0;
        let renderTotal = 0;
        let inputToVisibleTotal = 0;
        let ticksSkipped = 0;
        let memBytes = 0;

        for (let f = 0; f < inputs.length; f += 1) {
          const tFrameStart = performance.now();
          const tAbiStart = performance.now();
          const inRes = adapter.setInput(keysForInput(inputs[f]));
          const tAbiEnd = performance.now();
          if (inRes && inRes.ok === false) ticksSkipped += 1;

          const tGuestStart = performance.now();
          const res = adapter.runFrame();
          const tGuestEnd = performance.now();
          if (!res || res.ok === false || res.skipped === true) ticksSkipped += 1;

          const tRenderStart = performance.now();
          const frame = adapter.getFrame();
          const tRenderEnd = performance.now();
          if (!frame || typeof frame.width !== "number") ticksSkipped += 1;

          const guestElapsed = tGuestEnd - tGuestStart;
          frameTimes.push(tRenderEnd - tFrameStart);
          guestTimes.push(guestElapsed);
          abiTotal += tAbiEnd - tAbiStart;
          guestTotal += guestElapsed;
          renderTotal += tRenderEnd - tRenderStart;
          inputToVisibleTotal += tRenderEnd - tFrameStart;
        }

        const diag = adapter.getDiagnostics() ?? {};
        memBytes = Number.isInteger(diag.memBytes) ? Math.max(0, diag.memBytes) : 0;

        const tSnapStart = performance.now();
        const snap = adapter.snapshot();
        const snapshotMs = performance.now() - tSnapStart;
        if (!snap.ok) throw new Error(`adapter snapshot failed: ${snap.code} ${snap.reason}`);
        const preDigest = sha256Hex(Buffer.from(JSON.stringify(snap.envelope), "utf8"));
        const tRestoreStart = performance.now();
        const restoreRes = adapter.restore(snap.envelope);
        const restoreMs = performance.now() - tRestoreStart;
        if (restoreRes && restoreRes.ok === false) {
          throw new Error(`adapter restore failed: ${restoreRes.code} ${restoreRes.reason}`);
        }
        const post = adapter.snapshot();
        if (!post.ok) throw new Error(`adapter post-restore snapshot failed: ${post.code}`);
        const finalDigest = sha256Hex(Buffer.from(JSON.stringify(post.envelope), "utf8"));
        if (finalDigest !== preDigest) {
          throw new Error(`adapter ${spec.systemId} snapshot/restore digest mismatch`);
        }

        return {
          validateMs,
          compileMs: 0,
          coldLaunchMs,
          frameTimes,
          guestTimes,
          guestMsAvg: guestTotal / inputs.length,
          abiMsAvg: abiTotal / inputs.length,
          renderMsAvg: renderTotal / inputs.length,
          snapshotMs,
          restoreMs,
          inputToVisibleMsAvg: inputToVisibleTotal / inputs.length,
          finalDigest,
          ticksExecuted: inputs.length - ticksSkipped,
          ticksSkipped,
          peakMemoryBytes: memBytes,
          fuelUsedMaxPerFrame: Number.isInteger(diag.fuelUsed) ? diag.fuelUsed : 0,
          artifactBytes: fixtureBytes.byteLength,
          allFramesAreTypedArray: false,
          lastFrameIsTypedArray: false,
          audioUnderruns: Number.isInteger(diag.audioUnderruns) ? diag.audioUnderruns : 0,
        };
      } finally {
        host.close();
      }
    },
  };
}

export const HOST_BRIDGE_WORKLOAD_IDS = Object.freeze(PROFILES.map((p) => `${p.systemId}-roc-host`));

/** Builds host-bridge workloads; throws HostBridgeUnavailableError if the VM binary is absent. */
export async function getHostBridgeWorkloads(env = process.env) {
  const binary = resolveChip8StdioBinary(env);
  const createChip8Adapter = await loadAdapterFactory();
  return PROFILES.map((spec) => buildHostWorkload(spec, binary, createChip8Adapter));
}
