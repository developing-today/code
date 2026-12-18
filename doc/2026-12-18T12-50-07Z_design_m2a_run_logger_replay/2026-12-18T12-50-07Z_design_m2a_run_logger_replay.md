# M2a Design: Universal `id.run/v1` Run Logger, Server Replay API, Viewer & Local Cache Controls (#27657, #27664)

- **UTC Timestamp:** `2026-12-18T12-50-07Z`
- **Status:** Active design & implementation record
- **Milestone / Lane:** M2a (`feat/m2a-runs-replay`)
- **Epic & Tracking:** `#27657`, `#27664` (`doc/super/README.md`, `doc/super/granular-breakdown.md` `S13.1`–`S13.14`, `S14.6`, `S5.18`)

---

## 1. Request & Intent

Unify run recording, deterministic replay verification, and local cache management across every `roc-web-wasm` and Launchpad app (`player/`, `live/`, `super/`) under a canonical **`id.run/v1`** schema and `/try/runs/*` backend:

1. Capture every run's complete lifecycle (`start`, `pause`, `resume`, `restart`, `input`, `tick`, `setting`, `host_event`, `checkpoint`, `end`), distinguishing explicit `next_tick` (`#step`, `mode: "next_tick"`) from continuous `play` (`mode: "play"`), attributing `seat`/`playerId`, preserving `u64` `seed` for **all** apps, pinning `buildSha256`, recording exact `now` / host capability answers (`time.tick`, `time.now`, `players`, `schedule`), and never wiping run history via `location.reload()` on solo playable restarts.
2. Persist runs durably in per-owner Launchpad Durable Object SQLite (`player-runs-v1-<owner>`) + R2 `GRAPH_BLOBS` (`> 4096 B` batches) with staging-lease alarm GC (`sweepRuns`), consent-gated D1 `GRAPH` `runs_public` indexing, and immutable `app.run.v1` public graph actions (`src/graph.mjs` unmodified).
3. Provide a standalone & embedded Replay Viewer (`player/replay-viewer.mjs` + `player/replay.css`) supporting `/try/player/`, `?replay=<runId>`, and `GET /try/runs/:id?format=html`, with `Play/Pause`, `Next Tick`, `0.25x`–`8x` playback, checkpoint seek scrubber, cryptographic state-digest verification (`State diverged at update N`), offline `.idrun.json` / `.idpack` / `bundle.html` export & safe re-import, and a bounded local cache (`id-runs-v1`) + readback-verified Clear Cache UI (`0 B verified`).
4. Enforce hard Pool exclusion (`appId === "super-backroom-pool" || appId === "pool"` -> `leaderboard: { disabled: true, reason: "pool_has_no_score" }`).

---

## 2. Architecture & Key Decisions

### Decision 1: `runtime.mjs` Standalone & Synchronous SHA-256 in `live-session.mjs`

- `pkgs/id/examples/roc-web-wasm/web/runtime.mjs` MUST remain zero-import standalone because `build-starter.sh` copies it individually to `$dest/`, `$dest/store/`, and `$dest/player/`. It adds `computeWasmSha256(bytes)`, `WebWasmApp.fromModule(module, seed, options)`, and attaches `{ buildSha256, byteLength, seed }` on every `WebWasmApp` instance without breaking existing callers (`embed.mjs`, `app.mjs`, `midway.mjs`, `smoke.mjs`, `renderer.test.mjs`).
- `pkgs/id/examples/roc-web-wasm/web/live-session.mjs` MUST NOT static-import `./runtime.mjs` because `live/stage.sh` stages it alone as `$dest/live/session.mjs`. It preserves all `id.live.v1` exports (`LiveSession`, `verifyLiveReplay`, `replayDigest`, `Stepper`, `Timeline`, etc.) and adds canonical `id.run/v1`:
  - **Synchronous FIPS 180-4 SHA-256 (`sha256HexSync`)** matching `crypto.subtle.digest("SHA-256", ...)` bit-for-bit, plus `canonicalRunJson(value)` matching `super/sdk.mjs` (sorted keys, depth `< 32`, plain objects, finite numbers). Keeping `stateHash` generation synchronous inside `RunSession` eliminates async timing drift during `60 Hz` ticks and synchronous `#step`/`#pause`/`input` transitions.
  - **Canonical `id.run/v1` Header**: `{ format: "id.run/v1", runId, appId, appVersion, buildSha256, modeRoot, worldId?, cabinetId?, instanceId?, seed, settings, settingsHash, startedAt, participants: [{ seat, playerId, ... }], offline, consent: { privateArchive, publicGraph } }` with `seed` stored as canonical unsigned 64-bit decimal string (`BigInt.asUintN(64, BigInt(seed)).toString()`).
  - **Ordered Frame (`seq >= 1`, contiguous)**: `{ seq, kind, mode?, dtMs, nowMs?, seat, playerId?, offline, payload, stateHash? }`, `kind` in `["start", "pause", "resume", "restart", "input", "tick", "setting", "host_event", "checkpoint", "end"]`.
  - **Strict Lifecycle MBT**: `awaiting_start -> (playing | paused)` on `start` (`payload.paused` selects initial mode for paused-at-boot games like `pacifism` and `bricks`), `playing <-> paused` via `pause`/`resume`, `next_tick` permitted **only** while `paused` (leaves `paused === true`, sets `nextTickAssisted = true`), `play` ticks permitted **only** while `playing`, `end` terminal.
  - **Bounded Recording & Explicit Truncation**: Hard limits `32,768` frames, `16 MiB` total, `1 MiB` per frame. Overflow never drops frames silently; it marks `{ truncated: true, firstRetainedSeq, truncationReason, truncationBlockedOfficial: true }`.
  - **Adapters & Offline Codecs**: `fromLiveV1`/`toLiveV1`, `fromSuperSdkV1`/`toSuperSdkV1` (translating 0-based `seq`, `nextTick`, `settings` cleanly), plus `exportRunJson`, `exportRunPack` (`id.run-pack/v1` checksummed envelope), `exportStandaloneReplayHtml` (self-contained `bundle.html` with XSS-safe `<script type="application/json">` escaping and inline viewer), and `reimportRunBundle`.

### Decision 2: `src/runs.mjs` Per-Owner DO + R2 Offload + Consent-Gated D1 Graph

- **Storage Split**:
  - Hot per-account writes/reads live in per-owner Durable Object SQLite `player-runs-v1-<owner>` (`run_heads`, `run_batches`, `run_usage`, `run_rates`, `run_retired`), bounded at `200` runs / `128 MiB` per owner with automatic FIFO eviction of oldest ended unpinned runs.
  - Batches `> 4096 B` offload to R2 `GRAPH_BLOBS` (`runs/v1/<doId>/<runId>/b-<startSeq>-<sha16>.json`) using the exact staging-lease pattern from `src/save-objects.mjs` (`run_retired` + `sweepRuns` alarm hook in `PublicLaunchpad.alarm()`), verifying SHA-256 on every read (`503` on corruption).
  - Public opt-in (`consent.publicGraph === true`): upserts into disjoint D1 table `runs_public` in `env.GRAPH` and emits `"app.run.v1"` (`target: "id:app/" + appId`, `room: "runs"`, bounded JSON `<= 32 KiB`) via `graphResponse` in `src/graph.mjs` without modifying `src/graph.mjs`.
- **Fail-Closed Verification & Worker WASM `CompileError` Remediation**:
  - Cloudflare Workers (`workerd`) rejects dynamic `WebAssembly.compile(bytes)` / `WebAssembly.instantiate(ArrayBuffer)` in production (`CompileError: Wasm code generation disallowed by embedder`), whereas static `WebAssembly.Module` imports (`liveModule`, `realmModule`, `gardenModule` on `PublicLaunchpad`), trusted JS reducers (`super/rally.mjs`), Node test runners, and browsers (`'wasm-unsafe-eval'`) permit instantiation.
  - **Fail-closed contract**: `POST /try/runs/:id/verify` ALWAYS validates structure, contiguous `seq`, `settingsHash`, and `buildSha256` against `env.STARTER` (`/try/player/catalog.json` / `.wasm`). When dynamic WASM instantiation throws `CompileError` in production `workerd`, it **never** promotes `trust` to `"verified"`, returning `{ ok: true, verified: false, replayed: false, status: "unverified_wasm_worker_limit", trust: offline ? "offline" : "self_reported" }`. When a runnable engine diverges (`stateHash` mismatch at update `N`), it returns HTTP `422` with `State diverged at update N`.
  - **10x Verification Scaling Path**:
    1. Route non-precompiled WASM replay verification jobs through `id-explorer` Container (Node 22/24 or `wasmtime` CLI) via Queue/Service Binding so all 280+ Roc `-web.wasm` binaries execute with arbitrary CPU headroom beyond Worker isolate `10 ms–30 s` / `128 MiB` limits and without inflating the Worker bundle beyond `64 MiB`.
    2. Optionally group top curated Arcade `.wasm` builds into precompiled shard verification Workers (`8–16` `WebAssembly.Module` bindings per shard) for `< 5 ms` hot-path verification without Container cold-start latency.

### Decision 3: Non-Conflicting Player UI, Storage Preservation & Clear-Cache Safety

- **Zero edits to `player/player.css`, `player/index.html`, `player/boards.mjs`, `src/graph.mjs`, `src/league.mjs`, `super/`**:
  - `player.mjs` dynamically injects `<link rel="stylesheet" href="./replay.css" />` only `if (!edition)` (preserving single-file `ID-Midway.html` offline builds).
  - `#replay-panel` and `#cache-panel` mount **before** `#controls > details:last-child` (`Platform & session details`) so `player.css` tab selectors stay intact, and `replay.css` provides matching `[data-session-tab]` and `@media (max-width: 600px)` `44px` touch-target guarantees with zero inline `style=` attributes.
  - `player.mjs` instruments `app.update` / `app.sendHostEvent` / `app.reset` at the proxy boundary right after `instantiate` so Pacifism analog steering, `rhythmView`, `gridCanvas`, `boards.mjs` AI seat `2` moves, `#27591` `"thrust-on"`/`"thrust-off"`, `settle()` host timestamps (`time.tick`, `time.now`, `schedule`), and initial bootstrap commands are recorded seamlessly.
  - `#restart` keeps `location.reload()` for `playable === false` (`test/portable-browser.mjs:183`) after flushing to `id-runs-v1`, while solo `playable === true` restarts archive the prior run cleanly and re-instantiate in-tab without reloading!
  - `saves.mjs:26` expands `validProgress` `opponent` allowlist to `["shared", "easy", "tactical", "club", "master"]` (preserving `"other"` -> `400`).
  - `Clear Cache` only targets `id-runs-v1` (and optional `id-activity-v1` / `id-activity/v1/*`), NEVER touches `id-launchpad-device` / notebooks / manual saves / profiles, warns on unsynced local runs & `unsent: true` `id-player-progress` rows, and executes fresh read-only IDB/localStorage readback verification (`0 B verified`).

---

## 3. Verified when

This design is verified when ALL of the following hold simultaneously inside `/home/antigravity/developing-today/wt-m2a-runs`:

1. `node --check` succeeds on every modified/new `.mjs` file (`runtime.mjs`, `live-session.mjs`, `runs.mjs`, `player.mjs`, `replay-viewer.mjs`, `saves.mjs`, and new tests) and `src/public.ts` compiles cleanly via `esbuild`.
2. Seeded **PBT** and **MBT** tests in `pkgs/id-explorer/test/runs-*.test.mjs` and `test/replay-*.test.mjs` pass (naming explicit `// Oracle:` per `doc/agents/testing-doctrine.md`) across `canonicalRunJson`, `sha256HexSync === crypto.subtle`, lifecycle transitions, `next_tick` vs `play`, single-bit/frame tamper -> `State diverged at update N`, monotonic `seq` `409` conflicts, bounded FIFO eviction + readback-verified `Clear Cache`, and `.idrun.json`/`.idpack`/`bundle.html` round-trips.
3. Real **Miniflare (`workerd`)** Worker tests (`test/runs-worker.test.mjs`) pass covering `/try/runs/start`, `/frames` (`409` seq gap/conflict/after-end, `413` caps, `> 4 KiB` R2 offload), `GET /try/runs/:id` (JSON + HTML negotiation + private `404`), `GET /try/runs`, `POST /try/runs/:id/verify` (`422` divergence, fail-closed `CompileError` behavior, runnable JS/WASM deterministic verification, hard `pool` exclusion), `consent.publicGraph` -> `runs_public` + `app.run.v1` queryable in `/try/graph/api`, and `DELETE /try/runs/:id` + `sweepRuns` R2 GC.
4. Full `cd pkgs/id-explorer && npm test`, `test/saves.test.mjs`, `test/progress.test.mjs`, `test/live-*.test.mjs`, `test/player-narrow.test.mjs`, `test/offline-player.test.mjs`, and `python3 -I scripts/research_workflow.py check --repo-root .` pass with zero failures and zero edits to forbidden files.
