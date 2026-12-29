# worker-poc — plaza worlds in a Worker isolate (#2271)

PoC for developing-today/code#2271 (from the #2057 design): run one example
world **unmodified** in a Worker isolate (workerd / Durable Object with a
SQLite journal) and prove **journal equality** against the native wasmtime
host (`pkgs/id/crates/id-worlds/src/sandbox.rs`): per-step `(view, records, snapshot)` +
snapshot hash over an identical scripted input sequence, including a forced
cold start mid-sequence.

Pre-registered semantic differences (findings note on #2271, posted before
implementation): no fuel metering in Workers (CPU-time bound instead), and
the hosted loader refuses over-ceiling / `portability=native` manifests up
front where the native host traps at run time. Equality is claimed on state
evolution only, never on execution-budget behaviour.

## Layout

- `src/guest.ts` — `PlazaGuest`: drives a 9-export subset of the
  [Plaza ABI v1](../examples/roc-world/ABI.md) (`memory` plus 6 required
  exports: `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`,
  `plaza_view`, `plaza_out_len`, and 3 optional exports: `plaza_records`
  plus paired `plaza_snapshot`/`plaza_restore`; `DEFAULT_LIMITS.messageBytes`
  = 1 MiB), with the native host's alloc/free and output discipline (see the
  ABI table in the file header). Leaves the three v1 startup getters
  (`plaza_abi_version`, `plaza_compiler_dialect_version`,
  `plaza_state_codec_version`), `plaza_layout`, `plaza_wants`,
  `plaza_error_ptr`, and `plaza_error_len` unbound. Bytes path (Node) and
  module path (workerd) both supported.
- `src/manifest.ts` — hosted loader: refuses `portability=native` and
  declared memory over the 64MB hosted ceiling (#2057), naming the reason.
- `src/worker.ts` — one `WorldObject` Durable Object per world (bound as `WORLD` in `wrangler.toml`, migration `v1-sqlite`); its SQLite `journal` table
  is the source of truth. `POST /step` applies + journals (snapshot, view,
  records, hash); `GET /state` returns `{step, view, records, snapshotHash}`;
  `POST /cold-start` drops the in-memory guest so the next request restores
  from the journal via `plaza_restore`.
- `compare/` — the journal-equality harness. `isolate-runner.mjs` runs
  both scripted sequences through `PlazaGuest` (each also with a forced
  cold start mid-sequence; the two runs must agree), and `compare.mjs`
  diffs the per-step lines against the native reference
  (`../tests/worker_poc_reference.rs`, which drives the same sequences
  through the native wasmtime host and likewise asserts its own
  cold-start equality). Regenerate the reference and compare:

  ```sh
  cd pkgs/id
  WORKER_POC_REFERENCE_OUT=worker-poc/compare/native-reference.jsonl \
    cargo test --test worker_poc_reference -- --nocapture
  cd worker-poc && npm run compare
  ```

- `smoke/counter-smoke.mjs` — Node smoke over the prebuilt
  `../examples/roc-counter/counter.wasm`: seed + `inc`×3 with per-step
  view/records/snapshot-hash, a guest-level cold start (restore the step-2
  snapshot into a fresh instance, hash must match the uninterrupted run),
  and both loader-refusal assertions. `smoke/post-update-failure.mjs` drives
  `WorldObject` directly (using `smoke/compiled-wasm-loader.mjs` so Node can
  import wrangler's `CompiledWasm` `.wasm` binding as a `WebAssembly.Module`)
  with a one-shot post-update view failure and asserts the next step, single
  journal row, and cold-start restore contain only the successful event. Run
  all four smokes (`counter-smoke.mjs`, `participant-clamp.mjs`,
  `post-update-failure.mjs`, `participant-validation.mjs`) with
  `npm run smoke`, or only this regression with `npm run post-update-failure`
  (Node ≥ 22, no install needed for the smokes). Other `package.json` scripts:
  `npm run dev` (`wrangler dev`), `npm run typecheck` (`tsc --noEmit`), and
  `npm run do-cold-start`.

- `smoke/compiled-wasm-loader.mjs` — Node ESM loader hook used by
  `smoke/post-update-failure.mjs` so Node can import Wrangler's `CompiledWasm`
  `.wasm` binding as a `WebAssembly.Module` just as `workerd` does.

- `smoke/participant-validation.mjs` — the #4074 regression pin: `PlazaGuest.update` must reject participant value classes the native u64 host can never produce (NaN, -Infinity, negative/fractional) instead of silently coercing them. Run it on its own with `npm run participant-validation`; it also runs as part of `npm run smoke`.

- `smoke/participant-clamp.mjs` — the PR #3726 clamp-vs-wrap regression pin: participant IDs above `i32::MAX` must clamp like the native host instead of wrapping to a different participant. Run it on its own with `npm run participant-clamp`; it also runs as part of `npm run smoke`.

- `d1-journal-poc/` — separate local D1 journal-fit PoC (`worker.mjs`,
  `smoke.mjs`, `wrangler.toml`, and [`d1-journal-poc/README.md`](d1-journal-poc/README.md)),
  run via `node d1-journal-poc/smoke.mjs`.

## Status vs #2271 acceptance

- [x] Scaffold: TS isolate host instantiating the prebuilt counter guest,
      driving only the `plaza_*` ABI (this change).
- [x] Counter pipeline smoke green on the isolate side (2026-11-01, laptop
      Node 24): seed 0 + `inc`×3 → `count=0..3` in view and records, per-step
      snapshot hashes recorded in the run; guest-level cold start (restore
      step-2 snapshot, apply `inc`) reproduces the step-3 snapshot hash
      `4e07408562…` exactly.
- [x] DO host hardened per Codex review on this PR (2026-11-01): SQLite
      BLOB snapshots normalized to Uint8Array before plaza_restore, all
      request handling serialized (shared lazy-init promise; update -> hash
      -> journal insert is one unit), step inputs validated before any guest
      mutation with the guest discarded on any post-update failure before
      journal commit, guest output pointers normalized unsigned, wrangler
      declared in nix-common.nix.
      Smoke PASS + tsc clean after the fixes.
- [x] Counter sequence compared against the native reference runner
      (2026-11-01): `compare/compare.mjs` diffs the isolate host against
      `tests/worker_poc_reference.rs` (native `Sandbox` over the same
      scripted sequence) — all steps equal in (view, records, snapshot
      sha256).
- [x] tic-tac-toe scripted sequence (0,4,1,4-occupied,9-not-a-move,8,
      2-X-wins,3-after-win) equal on isolate and native hosts per step
      (2026-11-01, same harness): final records
      `{"board":"XXX-O---O","plays":5,"winner":"X"}` on both hosts; each
      host also asserts its own forced cold start mid-sequence (native
      after step 5, isolate after step 5) changes nothing.
- [x] Durable Object forced cold start mid-sequence under workerd
      (2026-11-01): `compare/do-cold-start.mjs` drives the counter
      through the real DO host — `/cold-start` after step 2 restores
      step 2 from the SQLite journal, a full `wrangler dev` restart
      (fresh DO instance) restores it again, and step 3's snapshot hash
      equals the native reference hash. Full harness run:
      `compare: PASS (13 steps equal)`, `do-cold-start: PASS`.
- [x] Hosted-loader refusals: `portability=native` and >64MB declared
      memory, each with the reason named (asserted in the smoke).
- [x] Findings note with the pre-registered differences posted on #2271.

Nothing here changes the native sandbox, the guest examples, or the plaza
ABI, and the native `WorldManifest` portability field is a separate Rust
follow-up that does not gate this PoC.

## Scheduling and deployment posture

- **Worker Cron Triggers**: neither [`wrangler.toml`](wrangler.toml) (`id-worker-poc`, SQLite
  `WorldObject` Durable Object bound as `WORLD`) nor [`d1-journal-poc/wrangler.toml`](d1-journal-poc/wrangler.toml)
  (`id-d1-journal-poc`, local-only placeholder D1 bindings) declares any
  Cloudflare `[triggers]` cron schedules.
- **Platform inventory**: [`pm-stack/platform/workers.json`](../../../pm-stack/platform/workers.json) lists both
  `id-worker-poc` and `id-d1-journal-poc` as `state: "not deployed"`,
  `deploy: "none"`, `workflow: null`, and `address: null` (proof-of-concept
  workers not deployed for service).
- **Schedule registry**: neither PoC worker has scheduled CI workflows or
  Cloudflare Cron Triggers, so neither requires an entry in
  [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
