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
import { sha256Hex } from "./workloads.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const PKGS_DIR = path.resolve(HERE, "..", "..", "..");
export const CHIP8_STDIO_BINARY_DEFAULT = path.join(
  PKGS_DIR,
  "id/apps/chip8/stdio/chip8-stdio",
);
const ADAPTER_PATH = path.join(PKGS_DIR, "id-explorer/platforms/adapters/chip8.mjs");
const FIXTURES_DIR = path.join(PKGS_DIR, "id-explorer/platforms/fixtures/chip8");

export const HOST_BRIDGE_SEED = 0x43483850;
const DEFAULT_READ_TIMEOUT_MS = 10_000;
const SLEEP_SAB = new Int32Array(new SharedArrayBuffer(4));

export class HostBridgeUnavailableError extends Error {}

export function resolveChip8StdioBinary(env = process.env) {
  const bin = env.CHIP8_STDIO_BINARY || CHIP8_STDIO_BINARY_DEFAULT;
  let stat;
  try {
    stat = fs.statSync(bin);
  } catch {
    throw new HostBridgeUnavailableError(
      `chip8-stdio binary not found at ${bin}; build it with ` +
        "`bash pkgs/id/apps/chip8/stdio/build.sh` (needs roc) or set CHIP8_STDIO_BINARY",
    );
  }
  if (!stat.isFile()) {
    throw new HostBridgeUnavailableError(
      `chip8-stdio binary path is not a regular file: ${bin}; set CHIP8_STDIO_BINARY to an executable file`,
    );
  }
  try {
    fs.accessSync(bin, fs.constants.X_OK);
  } catch {
    throw new HostBridgeUnavailableError(
      `chip8-stdio binary is not executable: ${bin}; run chmod +x or set CHIP8_STDIO_BINARY`,
    );
  }
  return bin;
}

// Match roc-stdio's MAX_LINE_BYTES. It counts CR, then strips it after
// reading LF. The same limit accommodates replies that feed back to restore.
// Keep one scratch buffer per host, growing only when needed.
const MAX_LINE_BYTES = 1024 * 1024;

function retryFifo(err, start, timeoutMs) {
  if (err.code !== "EAGAIN" && err.code !== "EWOULDBLOCK" && err.code !== "EINTR") throw err;
  const elapsed = performance.now() - start;
  if (elapsed >= 3 && elapsed < timeoutMs) {
    Atomics.wait(SLEEP_SAB, 0, 0, Math.min(2, timeoutMs - elapsed));
  }
}

function createLineReader() {
  let buf = Buffer.allocUnsafe(65536);
  let filled = false;

  function checkBoundary(fd) {
    // A read ending exactly at capacity cannot expose an adjacent reply.
    // Check again before the next write, while no request is outstanding.
    // A short read already exhausted the available bytes. No line protocol
    // can distinguish a reply sent after the check from the next response.
    if (!filled) return;
    let n;
    try {
      n = fs.readSync(fd, buf, 0, 1, null);
    } catch (err) {
      if (err.code === "EAGAIN" || err.code === "EWOULDBLOCK") return;
      throw err;
    }
    if (n === 0) throw new Error("chip8-stdio closed its output unexpectedly");
    throw new Error("unexpected data after chip8-stdio reply");
  }

  function readLineSync(fd, timeoutMs) {
    const start = performance.now();
    let used = 0;
    while (performance.now() - start < timeoutMs) {
      if (used === buf.length) {
        if (used > MAX_LINE_BYTES) throw new Error("chip8-stdio reply exceeds maximum length");
        const larger = Buffer.allocUnsafe(Math.min(used * 2, MAX_LINE_BYTES + 1));
        buf.copy(larger);
        buf = larger;
      }
      let n;
      try {
        n = fs.readSync(fd, buf, used, buf.length - used, null);
      } catch (err) {
        retryFifo(err, start, timeoutMs);
        continue;
      }
      if (n === 0) throw new Error("chip8-stdio closed its output unexpectedly");
      // Never scan stale bytes from a previous reply or decode a split UTF-8
      // character. Only one request is outstanding, so extra bytes are invalid.
      const nl = buf.subarray(used, used + n).indexOf(0x0a);
      used += n;
      if (nl < 0) continue;
      if (nl !== n - 1) throw new Error("unexpected data after chip8-stdio reply");
      filled = used === buf.length;
      const end = used - 1;
      return buf.toString("utf8", 0, end > 0 && buf[end - 1] === 0x0d ? end - 1 : end);
    }
    throw new Error(`chip8-stdio timed out waiting for output after ${timeoutMs}ms`);
  }
  return { readLineSync, checkBoundary };
}

// A child that stops reading must not block a long restore (or cleanup)
// before the reply timeout can run. Nonblocking FIFO writes may be partial.
function writeLineSync(fd, line, timeoutMs) {
  if (/[\r\n]/.test(line) || Buffer.byteLength(line) > MAX_LINE_BYTES) {
    throw new Error("invalid chip8-stdio input line");
  }
  const bytes = Buffer.from(`${line}\n`);
  const start = performance.now();
  let sent = 0;
  while (performance.now() - start < timeoutMs) {
    try {
      sent += fs.writeSync(fd, bytes, sent, bytes.length - sent);
      if (sent === bytes.length) return;
    } catch (err) {
      retryFifo(err, start, timeoutMs);
    }
  }
  throw new Error(`chip8-stdio timed out writing input after ${timeoutMs}ms`);
}

/**
 * Synchronous Game.roc VM host bridge over the compiled chip8-stdio binary.
 * Protocol: one request line -> exactly one reply line.
 */
export function createStdioVmHost(
  binary,
  { executionTier = "roc-stdio", readTimeoutMs = DEFAULT_READ_TIMEOUT_MS } = {},
) {
  if (!Number.isFinite(readTimeoutMs) || readTimeoutMs <= 0) {
    throw new RangeError("readTimeoutMs must be finite and positive");
  }
  const { readLineSync, checkBoundary } = createLineReader();
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "vmbench-host-"));
  const inPath = path.join(dir, "in");
  const outPath = path.join(dir, "out");
  let tmpInRd = null;
  let inFd = null;
  let childInFd = null;
  let outFd = null;
  let childOutFd = null;
  let child = null;
  let cleanedUp = false;
  let closed = false;
  let spawnError = null;

  function closeFd(fd) {
    if (fd === null) return null;
    try {
      fs.closeSync(fd);
    } catch {}
    return null;
  }

  function cleanup() {
    if (cleanedUp) return;
    cleanedUp = true;
    closed = true;
    if (child) {
      try {
        child.kill("SIGKILL");
      } catch {}
    }
    tmpInRd = closeFd(tmpInRd);
    inFd = closeFd(inFd);
    childInFd = closeFd(childInFd);
    outFd = closeFd(outFd);
    childOutFd = closeFd(childOutFd);
    try {
      fs.rmSync(dir, { recursive: true, force: true });
    } catch {}
  }

  let banner;
  try {
    execFileSync("mkfifo", [inPath, outPath]);
    // Open inPath without blocking: a temporary non-blocking reader unblocks
    // O_WRONLY (parent write end) and blocking O_RDONLY (child stdin).
    tmpInRd = fs.openSync(inPath, fs.constants.O_RDONLY | fs.constants.O_NONBLOCK);
    inFd = fs.openSync(inPath, fs.constants.O_WRONLY | fs.constants.O_NONBLOCK);
    childInFd = fs.openSync(inPath, fs.constants.O_RDONLY);
    tmpInRd = closeFd(tmpInRd);

    // Open outPath with O_RDONLY|O_NONBLOCK in the parent and O_WRONLY only for
    // the child so the parent keeps no write handle; child exit delivers EOF.
    outFd = fs.openSync(outPath, fs.constants.O_RDONLY | fs.constants.O_NONBLOCK);
    childOutFd = fs.openSync(outPath, fs.constants.O_WRONLY);

    child = spawn(binary, [], { stdio: [childInFd, childOutFd, "ignore"] });
    child.on("error", (e) => {
      spawnError = e;
    });

    // Immediately close child ends in the parent after spawn().
    childInFd = closeFd(childInFd);
    childOutFd = closeFd(childOutFd);

    banner = readLineSync(outFd, readTimeoutMs);
    if (!banner.startsWith("READY chip8")) {
      throw new Error(`unexpected chip8-stdio banner: ${JSON.stringify(banner)}`);
    }
  } catch (err) {
    cleanup();
    throw err;
  }

  function send(line) {
    if (closed) throw new Error("chip8-stdio host already closed");
    if (spawnError) throw spawnError;
    try {
      checkBoundary(outFd);
      writeLineSync(inFd, line, readTimeoutMs);
      return readLineSync(outFd, readTimeoutMs);
    } catch (error) {
      // Partial messages cannot be resynchronized on the next request.
      cleanup();
      throw error;
    }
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
        checkBoundary(outFd);
        writeLineSync(inFd, "quit", Math.min(readTimeoutMs, 1000));
        readLineSync(outFd, Math.min(readTimeoutMs, 1000));
      } catch {}
      cleanup();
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
          let frameSkipped = false;
          const tFrameStart = performance.now();
          const tAbiStart = performance.now();
          const inRes = adapter.setInput(keysForInput(inputs[f]));
          const tAbiEnd = performance.now();
          if (inRes && inRes.ok === false) frameSkipped = true;

          const tGuestStart = performance.now();
          const res = adapter.runFrame();
          const tGuestEnd = performance.now();
          if (!res || res.ok === false || res.skipped === true) frameSkipped = true;

          const tRenderStart = performance.now();
          const frame = adapter.getFrame();
          const tRenderEnd = performance.now();
          if (!frame || typeof frame.width !== "number") frameSkipped = true;

          if (frameSkipped) ticksSkipped += 1;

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
          ticksExecuted: Math.max(0, inputs.length - ticksSkipped),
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
