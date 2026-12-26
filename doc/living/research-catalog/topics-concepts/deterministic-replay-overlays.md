# Deterministic Replay Overlays

- **Status:** `Deep Research Complete`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#28438`, `#27664`
- **Related Entries:** [`id-run-v1.md`](../protocols-standards/id-run-v1.md), [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-23`
- **Tracking Issue(s):** `#28438`, `#27664`, `#20785`
- **Related Entries:** [`ggpo-rollback-netcode.md`](ggpo-rollback-netcode.md), [`fantasy-consoles-pico8-tic80-wasm4.md`](../software-tools/fantasy-consoles-pico8-tic80-wasm4.md), [`id-run-v1.md`](../protocols-standards/id-run-v1.md), [`id-leaderboard-v1.md`](../protocols-standards/id-leaderboard-v1.md), [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

**Deterministic replay overlays** render dozens or hundreds of historical attempts or rival runs simultaneously inside a live or scrubbing game viewport (popularized by _Super Meat Boy_ end-of-level death replays, _Trackmania_ racing ghosts, and _Celeste_ / _CelesteNET_ speedrun overlays). Beyond visual spectacle, stacked replays serve as a high-leverage player-learning loop (diagnosing exact failure frames and optimal lines) and as an **auditable proof artifact** when combined with cryptographic run envelopes ([`id-run-v1.md`](../protocols-standards/id-run-v1.md), [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md)).

This refresh upgrades the baseline entry with **keyframe delta-compression math**, **cross-platform IEEE-754 determinism hazards**, **rendering-cost scaling for 100+ ghosts**, and concrete integration notes for `id-replay-overlay` and `pkgs/id-explorer/player/replay-viewer.mjs`.

## 2. Architecture / Mechanics / Specification

### 2.1 Dual Representation: Input-Stream vs Keyframe-Indexed Trace

1. **Input-Only Replay (`(version_hash, seed, input_stream[])`)**:
   - **Size**: Tiny—at 60 Hz with 1–2 bytes/tick (bitmask + run-length encoding), a 5-minute run compresses to **< 5 KB**!
   - **Trade-off**: Seeking backward or scrubbing to tick $T$ requires re-simulating from tick $0 \to T$ (O($T$) latency).
2. **Keyframe-Indexed Hybrid (Recommended for Scrubbing & 100+ Ghosts)**:
   - Store the authoritative `(version_hash, seed, input_stream[])` for verification, plus optional **periodic state snapshots** (or lightweight **visual pose traces**: `(x, y, sprite_id, flags)` per tick) every $K$ ticks (e.g., every 60–300 ticks = 1–5 seconds).
   - **Scrubbing cost**: Bounded to at most $K$ ticks of re-simulation (e.g., `< 2 ms` for $K = 60$).
   - **Delta Compression**: Storing XOR/varint deltas between consecutive keyframe snapshots or pose frames cuts memory 5–10x when overlaying 100+ historical attempts simultaneously.

### 2.2 Determinism & Build-Version Pinning Invariants

Replaying an input stream across browsers, OSes, or future releases fails silently unless four invariants hold:

1. **Exact Build / Content-Hash Pinning**: Every replay envelope MUST bind to the exact game logic content hash (`wasm_sha256` / `blake3` or immutable version tag). Any physics tweak invalidates input-only replays from older versions (whereas recorded visual pose traces remain watchable as legacy ghosts).
2. **Integer / Fixed-Point Simulation Core**: Avoid platform-dependent IEEE-754 `fma`, `sin`/`cos`/`atan2` libc/JS differences, and non-deterministic `HashMap` iteration order (identical to [`ggpo-rollback-netcode.md`](ggpo-rollback-netcode.md)).
3. **Checkpoint State Hashes**: Embedding periodic state digests inside `id-run-v1` detects desyncs immediately during offline validation or leaderboard auditing rather than letting a corrupted ghost wander off-screen.
4. **Decoupled Ghost Rendering**: Live gameplay simulation runs once; stacked ghosts read pre-extracted or batched pose arrays and render in a single instanced/batched canvas pass with configurable opacity decay (`alpha = clamp(0.15, 0.85)`), color coding (PB, WR, last attempt, cohort), and culling beyond a configurable ghost cap.

### 2.3 User Controls & Accessibility

- Playback controls: play/pause, timeline scrubber, speed multiplier (`0.25x`, `0.5x`, `1x`, `2x`, `4x`), single-frame step (`-1f` / `+1f`), attempt filter (Personal Best, World Record, Friends, Last N Attempts), and opacity/high-contrast toggle.
- **Reduced Motion (`prefers-reduced-motion`)**: Default to showing only 1–3 high-contrast ghost outlines or static trajectory trails rather than 50+ rapidly flickering sprites (`ux-mobile-accessibility.md`).

### 2.4 Cross-Platform, Wasm & Android Implications

- **Mobile WebView (`:launchpad`)**: Simulating 100 live Wasm instances in parallel will blow mobile RAM and the 8.33/16.67 ms frame budget (`latency-ladder.md`). Always pre-bake or stream lightweight **pose traces** for background ghosts while reserving full deterministic Wasm re-simulation for verification and single-run scrubbing.
- **Offline-First Storage**: Input streams (`< 5 KB`/run) easily fit in browser IndexedDB / Android local storage and sync over Iroh/ID Graph without bloating bandwidth.

## 3. State of the Art & Prior Art

- _**Super Meat Boy**_: Iconic end-of-level simultaneous death-replay cascade; makes dozens of failures feel rewarding rather than frustrating.
- _**Trackmania**_: Gold-standard ghost filtering (PB, medal ghosts, regional/world records, live split deltas) with deterministic vehicle physics.
- **_Celeste_ & _CelesteNET_**: Frame-accurate TAS/speedrun input playback and live multi-player ghost overlays.
- **Key Trade-Offs & Verified Failure Modes**:
  1. **Version-Drift Ghost Rot (Verified)**: Updating a game's physics breaks old input-only replays unless old Wasm builds are content-addressed and retained (or pose-trace fallbacks are cached alongside input logs).
  2. **Visual Clutter at High Ghost Counts (Verified)**: Overlaying > 20 opaque ghosts obscures hazards and player hitboxes; requires alpha scaling, z-ordering (active player strictly on top), and trail-only mode.
  3. **Scrubbing Stutter Without Keyframes (Verified)**: Re-simulating 10,000+ ticks on every slider drag event freezes the browser main thread; throttle scrub ticks and cache periodic keyframes.

## 4. Related Entities for Recursive Discovery

- [`ggpo-rollback-netcode.md`](ggpo-rollback-netcode.md) — Shared deterministic tick + snapshot ring buffer engine.
- `fixed-point-deterministic-physics` (queued) — Eliminating cross-ISA float drift in replayable simulations.
- `tas-input-formats-bk2-fm2` (queued) — Tool-Assisted Speedrun (BizHawk `.bk2`, FCEUX `.fm2`) replay container formats and verification conventions.

## Supplemental: Relevance to `developing-today/code`

- Explicit mandate in `#28438` (Spec 1/3).
- `pkgs/id/packages/id-replay-overlay/` (pure Roc package on `main`, exporting `Overlay` with canonical JSON schema `"id.replay-overlay/v1"` and fixed-point playback controls) and `pkgs/id-explorer/player/replay-viewer.mjs` provide the foundation, with 10 apps referencing replay overlays in `pkgs/id/apps/*/app.toml` (`arc-sling`, `axiom-blocks`, `chain-blobs`, `chomper-maze`, `daily-lexicon`, `echo-spire`, `ghost-armada`, `orb-merge`, `stix-slice`, `tetromino-well`).
- **Mandated by `#28438` (Spec 1/3)** and already scaffolded in Wave 2 (`doc/roc-arcade-program/STATUS.md`):
  - `id-replay-overlay` (zero-dependency pure Roc package in `pkgs/id/packages/`, passing `146/146` Wave 2 kit tests).
  - `pkgs/id-explorer/player/replay-viewer.mjs` (`test/replay-*.test.mjs`: `28/28 PASS`, visually verified via `doc/roc-arcade-program/media/screenshots/replay-overlay-demo`).
- **Concrete Next Actions**:
  1. Add optional **periodic keyframe + pose-trace caching** and **state-hash checkpoints** to `id-replay-overlay` / `replay-viewer.mjs` so scrubbing long runs stays `< 2 ms` and 50+ stacked ghosts render at 60 FPS on Android WebView without spawning multiple Wasm instances.
  2. Pin every `id-run-v1` replay envelope to the exact Roc Wasm module hash so legacy runs degrade cleanly to pose-trace playback if a game's physics version increments.
