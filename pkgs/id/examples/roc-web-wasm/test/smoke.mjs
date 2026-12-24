#!/usr/bin/env node
// End-to-end smoke suite for the standalone `roc-web-wasm` platform and all
// Contract: ../ABI.md (`web_*` ABI v1) and ../platform.roc.
// four generic Roc apps (tic-tac-toe, space-invaders, checkers, chess).
//
// Drives each built `*-web.wasm` module directly through `web/runtime.mjs`
// (the exact same ES module the browser launcher uses) with zero server and
// zero WASM imports.

import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  WebWasmApp,
  encodeKeyEvent,
  parseTickIntervals,
  parseView,
  wantsPlayers,
} from "../web/runtime.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const appsDir = join(here, "..", "..", "..", "apps");

const assert = (cond, msg) => {
  if (!cond) {
    console.error(`roc-web-wasm smoke FAIL: ${msg}`);
    process.exit(1);
  }
};

async function loadApp(appId, seed = 0n) {
  const wasmPath = join(appsDir, appId, "web", `${appId}-web.wasm`);
  const bytes = await readFile(wasmPath);
  const app = await WebWasmApp.instantiate(bytes, seed);
  assert(app.abiVersion() === 1, `${appId}: expected web_abi_version === 1`);
  return app;
}

// 1. Key encoder parity sanity checks
assert(encodeKeyEvent({ key: "ArrowLeft" }) === "\x1b[D", "ArrowLeft encoding");
assert(encodeKeyEvent({ key: "Enter" }) === "\r", "Enter encoding");
assert(encodeKeyEvent({ key: " " }) === " ", "Space encoding");
assert(encodeKeyEvent({ key: "d" }) === "d", "printable encoding");

// 2. Tic-Tac-Toe
{
  const app = await loadApp("tic-tac-toe", 0n);
  const opening = parseView(app.view());
  assert(opening.kind === "text", "tic-tac-toe should render plain text");
  assert(opening.text.startsWith("---------"), `unexpected opening view: ${opening.text}`);

  for (const cell of ["0", "3", "1", "4", "2"]) {
    app.update(1, cell);
  }
  const recs = app.records();
  assert(recs.winner === "X" && recs.plays === 5, `unexpected ttt records: ${JSON.stringify(recs)}`);

  // Post-win move is ignored
  app.update(2, "5");
  assert(app.records().plays === 5, "tic-tac-toe should ignore moves after win");

  // Snapshot / restore round-trip
  const snap = app.snapshot();
  const fresh = await loadApp("tic-tac-toe", 0n);
  fresh.restore(snap);
  assert(fresh.recordsRaw() === app.recordsRaw(), "tic-tac-toe snapshot/restore mismatch");
  console.log(`SMOKE_OK tic-tac-toe ${app.recordsRaw()}`);
}

// 3. Space Invaders
{
  const app = await loadApp("space-invaders", 0n);
  const intervals = parseTickIntervals(app.wants());
  assert(intervals.includes(1000), `space-invaders should subscribe to time.tick:1000, got ${intervals}`);

  const opening = parseView(app.view());
  assert(
    opening.kind === "screen" && opening.width === 40 && opening.height === 22,
    "space-invaders opening view should be 40x22 Screen JSON",
  );
  const siSpans = opening.styles.flat();
  assert(
    siSpans.length > 0 && siSpans.every((s) => typeof s.length === "number" && s.length > 0),
    `space-invaders expected non-empty Screen style spans with canonical length, got ${siSpans.length}`,
  );

  // Scripted playthrough: step right, fire, 5 ticks -> kills 1 alien (score 10)
  app.update(1, "d");
  app.update(1, " ");
  for (let i = 0; i < 5; i++) {
    app.sendHostEvent({ cap: "time.tick", interval: 1000, now: i + 1 });
  }
  const recs = app.records();
  assert(
    recs.score === 10 && recs.aliens_left === 31 && recs.ticks === 5 && recs.phase === "playing",
    `space-invaders unexpected records: ${JSON.stringify(recs)}`,
  );

  const snap = app.snapshot();
  const fresh = await loadApp("space-invaders", 0n);
  fresh.restore(snap);
  assert(fresh.recordsRaw() === app.recordsRaw(), "space-invaders snapshot/restore mismatch");
  console.log(`SMOKE_OK space-invaders ${app.recordsRaw()}`);
}

// 4. Checkers
{
  const app = await loadApp("checkers", 0n);
  assert(wantsPlayers(app.wants()), "checkers should subscribe to players");
  const opening = parseView(app.view());
  assert(opening.kind === "screen", "checkers should render Screen JSON");
  const ckSpans = opening.styles.flat();
  assert(
    ckSpans.length > 0 && ckSpans.every((s) => typeof s.length === "number" && s.length > 0),
    `checkers expected non-empty Screen style spans with canonical length, got ${ckSpans.length}`,
  );

  app.sendHostEvent({
    cap: "players",
    event: "joined",
    participant: { id: 1, name: "web-p1" },
  });
  // Move cursor onto a red piece, select, move up-right, confirm -> AI replies
  app.update(1, "a");
  app.update(1, " wd ");
  const recs = app.records();
  assert(
    recs.plies === 2 && recs.turn === "red" && recs.red_player === "web-p1" && recs.black_player === "AI",
    `checkers unexpected records: ${JSON.stringify(recs)}`,
  );

  const snap = app.snapshot();
  const fresh = await loadApp("checkers", 0n);
  fresh.restore(snap);
  assert(fresh.recordsRaw() === app.recordsRaw(), "checkers snapshot/restore mismatch");
  console.log(`SMOKE_OK checkers ${app.recordsRaw()}`);
}

// 5. Chess
{
  const app = await loadApp("chess", 0n);
  assert(wantsPlayers(app.wants()), "chess should subscribe to players");
  const opening = parseView(app.view());
  assert(opening.kind === "screen", "chess should render Screen JSON");
  const chSpans = opening.styles.flat();
  assert(
    chSpans.length > 0 && chSpans.every((s) => typeof s.length === "number" && s.length > 0),
    `chess expected non-empty Screen style spans with canonical length, got ${chSpans.length}`,
  );

  app.sendHostEvent({
    cap: "players",
    event: "joined",
    participant: { id: 1, name: "web-p1" },
  });
  // Take white seat, select e2 pawn, advance two squares to e4 -> AI replies
  app.update(1, "x");
  app.update(1, " ww ");
  const recs = app.records();
  assert(
    recs.plies === 2 && recs.turn === "white" && recs.white_player === "web-p1" && recs.black_player === "AI",
    `chess unexpected records: ${JSON.stringify(recs)}`,
  );

  const snap = app.snapshot();
  const fresh = await loadApp("chess", 0n);
  fresh.restore(snap);
  assert(fresh.recordsRaw() === app.recordsRaw(), "chess snapshot/restore mismatch");
  console.log(`SMOKE_OK chess ${app.recordsRaw()}`);
}

console.log("ALL 4 roc-web-wasm APPS PASSED SMOKE VERIFICATION");
