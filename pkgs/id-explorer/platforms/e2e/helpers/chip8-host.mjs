// Genuine Roc CHIP-8 WebAssembly build & Node host bridge helper (Epic #31813).
//
// Compiles ONLY the target repository's unmodified `pkgs/id/apps/chip8/web/main.roc`
// + `pkgs/id/examples/roc-web-wasm/host` via `zig` + `roc` into an isolated `/tmp`
// build directory (always cleaned up in `finally`), and instantiates the real
// compiled `chip8-web.wasm` via `pkgs/id/examples/roc-web-wasm/web/runtime.mjs`
// (`WebWasmApp`) with ZERO JavaScript opcode simulation.

import assert from "node:assert/strict";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { getRepoRoot, runCli } from "./env.mjs";

const activeTempDirs = new Set();
let exitCleanupRegistered = false;

function cleanupActiveTempDirs() {
  for (const dir of activeTempDirs) {
    try {
      rmSync(dir, { recursive: true, force: true });
    } catch {
      // Best-effort cleanup on process exit.
    }
    activeTempDirs.delete(dir);
  }
}

function trackTempDir(dir) {
  if (!exitCleanupRegistered) {
    exitCleanupRegistered = true;
    process.on("exit", cleanupActiveTempDirs);
  }
  activeTempDirs.add(dir);
  return dir;
}

function untrackAndRemoveTempDir(dir) {
  try {
    rmSync(dir, { recursive: true, force: true });
  } finally {
    if (!existsSync(dir)) activeTempDirs.delete(dir);
  }
}

/**
 * Locate a staged `chip8-web.wasm` in `repoRoot`, or compile `repoRoot`'s
 * unmodified `pkgs/id/apps/chip8/web/main.roc` into an isolated `/tmp` directory
 * using `zig` + `roc` without mutating the repository worktree.
 *
 * Always cleans up its temporary build directory in `finally` before returning
 * the compiled WASM bytes.
 */
export function resolveOrBuildChip8WebWasm(repoRoot = getRepoRoot()) {
  const root = path.resolve(repoRoot);
  const stagedCandidates = [
    path.join(root, "pkgs/id-explorer/built/try/player/apps/chip8-web.wasm"),
    path.join(root, "pkgs/id/examples/roc-web-wasm/web/apps/chip8-web.wasm"),
    path.join(root, "pkgs/id/apps/chip8/web/chip8-web.wasm"),
  ];
  for (const candidate of stagedCandidates) {
    if (existsSync(candidate)) {
      return readFileSync(candidate);
    }
  }

  const idRoot = path.join(root, "pkgs/id");
  const tmpBuildDir = trackTempDir(mkdtempSync(path.join(os.tmpdir(), "e2e-t4-chip8-wasm-")));
  try {
    mkdirSync(path.join(tmpBuildDir, "examples/roc-web-wasm/targets/wasm32"), { recursive: true });
    mkdirSync(path.join(tmpBuildDir, "apps/chip8/web"), { recursive: true });
    mkdirSync(path.join(tmpBuildDir, "packages"), { recursive: true });

    cpSync(
      path.join(idRoot, "examples/roc-web-wasm/host"),
      path.join(tmpBuildDir, "examples/roc-web-wasm/host"),
      { recursive: true },
    );
    cpSync(
      path.join(idRoot, "examples/roc-web-wasm/platform.roc"),
      path.join(tmpBuildDir, "examples/roc-web-wasm/platform.roc"),
    );
    symlinkSync(path.join(idRoot, "examples/roc-world"), path.join(tmpBuildDir, "examples/roc-world"));
    symlinkSync(path.join(idRoot, "packages/id-rng"), path.join(tmpBuildDir, "packages/id-rng"));
    symlinkSync(path.join(idRoot, "apps/chip8/game"), path.join(tmpBuildDir, "apps/chip8/game"));
    cpSync(
      path.join(idRoot, "apps/chip8/web/main.roc"),
      path.join(tmpBuildDir, "apps/chip8/web/main.roc"),
    );

    const zigRes = runCli(
      "zig",
      [
        "build",
        "--cache-dir",
        path.join(tmpBuildDir, "zig-cache"),
        "--global-cache-dir",
        path.join(tmpBuildDir, "zig-global"),
      ],
      { cwd: path.join(tmpBuildDir, "examples/roc-web-wasm/host"), timeoutMs: 60000 },
    );
    assert.equal(
      zigRes.status,
      0,
      `zig build of roc-web-wasm host.wasm failed (exit ${zigRes.status}): ${zigRes.stderr}`,
    );

    const outWasm = path.join(tmpBuildDir, "chip8-web.wasm");
    const rocRes = runCli(
      "roc",
      [
        "build",
        path.join(tmpBuildDir, "apps/chip8/web/main.roc"),
        "--target=wasm32",
        // Match apps/chip8/web/build.sh. Reserve two of 129 pages for static data.
        "--wasm-memory=8454144",
        "--wasm-stack-size=8323072",
        `--output=${outWasm}`,
      ],
      { cwd: tmpBuildDir, timeoutMs: 120000 },
    );
    assert.equal(
      rocRes.status,
      0,
      `roc build of chip8-web.wasm failed (exit ${rocRes.status}):\nstdout: ${rocRes.stdout}\nstderr: ${rocRes.stderr}`,
    );
    assert.equal(existsSync(outWasm), true, "roc build succeeded without emitting chip8-web.wasm");
    return readFileSync(outWasm);
  } finally {
    untrackAndRemoveTempDir(tmpBuildDir);
  }
}

/**
 * Instantiate the genuine compiled `chip8-web.wasm` binary in Node via
 * `pkgs/id/examples/roc-web-wasm/web/runtime.mjs` (`WebWasmApp`) and expose the
 * synchronous host bridge contract expected by `pkgs/id-explorer/platforms/adapters/chip8.mjs`:
 *   `{ executionTier: "roc-wasm", dispatch, records, snapshot, restore, view }`.
 *
 * Talks strictly to the real compiled `Game.roc` WASM binary (zero JS opcode simulation).
 */
export async function createRealChip8WasmHost(
  wasmBytes,
  { repoRoot = getRepoRoot(), seed = 1n } = {},
) {
  const root = path.resolve(repoRoot);
  const runtimePath = path.join(root, "pkgs/id/examples/roc-web-wasm/web/runtime.mjs");
  if (!existsSync(runtimePath)) {
    throw new Error(`roc-web-wasm runtime.mjs not found at ${runtimePath}`);
  }
  const { WebWasmApp } = await import(pathToFileURL(runtimePath).href);
  const app = await WebWasmApp.instantiate(wasmBytes, seed);
  return Object.freeze({
    executionTier: "roc-wasm",
    dispatch(commandStr) {
      app.update(1, String(commandStr));
    },
    records() {
      return app.recordsRaw();
    },
    snapshot() {
      return app.snapshot();
    },
    restore(snapshotJson) {
      app.restore(String(snapshotJson));
    },
    view() {
      return app.view();
    },
  });
}
