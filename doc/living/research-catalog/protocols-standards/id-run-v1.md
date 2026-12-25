# `id.run/v1` Run Log & Replay Envelope

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Lane:** `lane1-games-and-engines`
- **Tracking Issue(s):** `#27664`, `#28438`, `#28275`, `#28437`, `#20785`
- **Related Entries:** [`id-leaderboard-v1.md`](id-leaderboard-v1.md), [`deterministic-replay-overlays.md`](../topics-concepts/deterministic-replay-overlays.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md), [`fixed-point-determinism-cross-arch-physics.md`](../topics-concepts/fixed-point-determinism-cross-arch-physics.md), [`mister-fpga-cycle-accurate-arcade-preservation.md`](../topics-concepts/mister-fpga-cycle-accurate-arcade-preservation.md)
- **Last Researched:** `2026-12-21`
- **Next Refresh:** `2027-03-21`
- **Tracking Issue(s):** `#27664`, `#28438`, `#28275`
- **Related Entries:** [`id-leaderboard-v1.md`](id-leaderboard-v1.md), [`deterministic-replay-overlays.md`](../topics-concepts/deterministic-replay-overlays.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

`id.run/v1` is the canonical schema for recording deterministic game and interactive app runs, capturing initial seeds, build hashes, host controls, input transcripts, periodic state digests, and consent flags.

## 2. Architecture / Mechanics / Specification

- Distinguishes manual stepping (`next_tick`) from real-time play (`play`).
- Records `seed`, `buildSha256`, `stateHash`, settings, pause/resume/restart frames, and ordered inputs.
- Stored in per-owner DO + R2 `GRAPH_BLOBS`, with consent-gated publication to D1 `runs_public`/`app.run.v1`.

## 3. State of the Art & Prior Art

Comparable to TAS (tool-assisted speedrun) movie formats (`.fm2`, `.bk2`), StarCraft/Age of Empires lockstep replays, and Doom `.lmp` demos. Strengths: tiny byte footprint, cryptographic tamper resistance, exact step-seek playback. Limits: build-version drift breaks naive replay without archived validator WASM modules.

## 4. Related Entities for Recursive Discovery

- TAS input movie formats (`.fm2`/`.bk2`)
- Deterministic floating-point / fixed-point math

## Supplemental: Relevance to `developing-today/code`

- **Wasm as Canonical Validator Target:** Compiling each arcade game's pure simulation core to a deterministic Wasm module (with `buildSha256` content addressing in R2) lets browsers, Android WebViews/native hosts, and Cloudflare Workers execute the exact same bytecode instruction semantics—eliminating native x86-64 vs. Arm64 compiler-flag divergence.

## 6. Related Entities for Recursive Discovery

- [`fixed-point-determinism-cross-arch-physics.md`](../topics-concepts/fixed-point-determinism-cross-arch-physics.md)
- TAS input movie formats (`.fm2`, `.bk2`) and Doom `.lmp` fixed-point demo archives
- Content-addressed validator Wasm bundles in R2 (`signed-validators-offline-audit.md`)

## 7. Concrete Relevance to `developing-today/code`

- **Current Implementation:** Implemented in M2a (`doc/2026-12-18T12-50-07Z_design_m2a_run_logger_replay/`), `src/runs.mjs`, `replay-viewer.mjs`, and `score-verifier.mjs`.
- **Actionable Rollout (`#27664`, `#28437`):**
  1. Expand `id.run/v1` SDK integration beyond Comet Rally to all Super / ROC Arcade Catalog cabinets.
  2. Enforce a CI **determinism gate** for every cabinet: replay a recorded golden `id.run/v1` transcript across two distinct runtimes (e.g., Node/V8 and headless browser or native/Wasm) and assert identical per-60-tick `stateHash` digests.
  3. Archive immutable validator Wasm/JS bundles keyed by `buildSha256` in R2 so historical `runs_public` entries remain permanently verifiable.

## 8. Primary Citations & Links

- [Box2D — Cross-Platform Determinism (FMA, Fast-Math & Custom Trig)](https://box2d.org/posts/2024/08/determinism/)
- [Gaffer On Games — Floating Point Determinism](https://gafferongames.com/post/floating_point_determinism/)
- [Ruoyu Sun — Game Networking Demystified, Part II: Deterministic Simulation](https://ruoyusun.com/2019/03/29/game-networking-2.html)
- [SnapNet — Netcode Architectures Part 1: Lockstep](https://www.snapnet.dev/blog/netcode-architectures-part-1-lockstep/)

## 5. Cross-Platform, Wasm & Android Implications

1. **Floating-Point Drift Across Browser/CPU Validators (Verified):** Replaying a client-recorded `id.run/v1` transcript inside a server/Cloudflare Worker validator can desync if simulation code relies on hardware FMA (`a + b * c` single-rounding), `-ffast-math`, or platform-specific `libm` transcendentals (`atan2f`, `sinf`, `cosf`). Cross-platform determinism requires either **fixed-point integer math** (`Q16.16`/`Q32.32`) or strict IEEE-754 with `-ffp-contract=off`, no fast-math, and deterministic software trig approximations ([Box2D Determinism](https://box2d.org/posts/2024/08/determinism/)).
2. **Unordered Container Iteration & Allocation Order (Verified):** Iterating over hash maps/sets with randomized hash seeds (Rust `HashMap` / JS object key quirks on integer-like keys) causes silent simulation divergence; deterministic loops must use sorted collections (`BTreeMap` / explicit entity ID sorting).
3. **Validator Build Drift:** Updating game tuning or physics without pinning `buildSha256` to an immutable archived validator Wasm module invalidates historical leaderboard replays.
4. **Periodic Checksum Granularity:** Computing `stateHash` only at run end makes desyncs impossible to localize; periodic per-N-tick SHA-256/BLAKE3 state digests (e.g., every 60 ticks) pinpoint the exact divergence frame during CI soak tests.

## 4. Failure Modes & Cross-Architecture Desync Hazards

| Format / System                               | Input Model                                                 | Determinism Strategy                                                             | Strengths / Limits                                                                                                                                                                                                           |
| --------------------------------------------- | ----------------------------------------------------------- | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`id.run/v1`**                               | Ordered per-tick inputs + host control frames + `stateHash` | Fixed-tick logic + archived validator (`buildSha256`)                            | Tiny byte footprint, tamper-evident, browser/worker verifiable; requires archived validator per build                                                                                                                        |
| **TAS Movies (`.fm2`, `.bk2`)**               | Frame-indexed controller bitmasks                           | Cycle/frame-accurate emulator core pinned to exact version                       | Exact frame-seek playback; breaks across emulator accuracy updates                                                                                                                                                           |
| **RTS Lockstep (StarCraft / SupCom / Box2D)** | Tick-indexed commands + periodic checksums                  | Fixed-point (SC2) or locked IEEE-754 + `-ffp-contract=off` + custom trig (Box2D) | Tiny bandwidth; desyncs instantly on unordered maps, FMA, or `libm` drift ([Box2D Determinism](https://box2d.org/posts/2024/08/determinism/), [Gaffer On Games](https://gafferongames.com/post/floating_point_determinism/)) |
| **Doom `.lmp` Demos**                         | 4-byte per-tic command records (35 Hz)                      | Pure integer / fixed-point (`fixed_t` 16.16) + 256-byte RNG table                | Still replays bit-identically 30+ years later                                                                                                                                                                                |

## 3. State of the Art & Prior Art Comparison

- **Execution Modes (Repo Normative):** Explicitly distinguishes manual single-stepping (`next_tick`) from real-time play (`play`), ensuring debugging/TAS inspection and live arcade sessions share one transcript representation.
- **Envelope Fields (Repo Normative):** Captures `seed`, `buildSha256`, `stateHash` checkpoints, cabinet settings, pause/resume/restart frames, and strictly ordered per-tick inputs.
- **Storage & Consent Boundary (Repo Normative):** Persisted in per-owner Durable Objects (DO) + R2 `GRAPH_BLOBS`, with explicit consent-gated publication to D1 `runs_public` / `app.run.v1` for leaderboard verification (`id-leaderboard-v1.md`).
- **Simulation-to-View Isolation (Verified Best Practice):** Deterministic replay requires strict separation between fixed-tick simulation logic (e.g., 60 Hz logic step driven solely by canonicalized inputs) and variable-rate view/animation/audio rendering; simulation logic must never branch on wall-clock time, animation completion callbacks, or host frame deltas ([Game Networking Demystified Part II](https://ruoyusun.com/2019/03/29/game-networking-2.html)).

## 2. Architecture, Mechanics & Specification

`id.run/v1` is the canonical schema in `developing-today/code` for recording deterministic game and interactive app runs—capturing initial PRNG seeds, build hashes (`buildSha256`), host control events, ordered per-tick input transcripts, periodic state digests (`stateHash`), and publication consent flags. This refresh expands the active baseline with cross-platform determinism invariants (floating-point vs. fixed-point, FMA, `libm` trig, hash-map iteration order), TAS/lockstep replay comparisons, and verifiable validator-Wasm archival requirements for the ROC Arcade Catalog (`#28437`).

- **Status:** `Researched (Deep — Refreshed)`
- Implemented in M2a (`doc/2026-12-18T12-50-07Z_design_m2a_run_logger_replay/`), `pkgs/id-explorer/src/runs.mjs`, `pkgs/id-explorer/player/replay-viewer.mjs`, and `pkgs/id-explorer/src/score-verifier.mjs`.
- Gap: among Super arcade cabinets, only Comet Rally initially integrated the full SDK; expanding coverage across all games is tracked under `#27664`.
