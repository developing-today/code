---
created: 2026-12-21
last-modified: 2026-12-21
revision: 1
---

# Research Catalog Status Tracker — Lane 1 Batch 007 (`games-and-engines`)

- **Lane:** `lane-1` (`games-and-engines`)
- **Batch:** `research-library-lane1-b007-v1`
- **Base SHA:** `bf7563d0e2fbef75b4b35a79f5bd2304a972d69e`
- **Updated At:** `2026-12-21T06:24:00Z`
- **Epic / Catalog:** `#20785`, `#28437` (honors `doc/roc-arcade-program/games/` without duplicating per-game entries)
- **Disjointness:** 100% file-disjoint from Lane 1 Batches 001–006 and all Lane 2, Lane 3, and Lane 4 batches.

## Synchronized Queue & Completion Table

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue/PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| [`playdate-pulp-1bit-handheld-architecture`](software-tools/playdate-pulp-1bit-handheld-architecture.md) | `software-tool` | `lane-1` | `Deep Research Complete` | `2026-12-21` | `2027-03-21` | `game-audio-tracker-mod-xm-sf2-synthesis`, `ruffle-flash-wasm-preservation-runtime`, `ux-mobile-accessibility` | `#20785`, `#28437` | Playdate (168 MHz Cortex-M7F, 16 MB RAM, `400×240` 1-bit `12 KB` framebuffer, analog crank) + Pulp browser maker prove 2-tier authoring & 1-bit readability map cleanly to `id-embedded` / Tanmatsu / ROC Arcade. | Prototype normalized `crankDeltaDeg` rotary input contract with keyboard/touch accessibility fallbacks. |
| [`procedural-generation-wfc-seeded-prng-deep`](topics-concepts/procedural-generation-wfc-seeded-prng-deep.md) | `topic-concept` | `lane-1` | `Deep Research Complete` | `2026-12-21` | `2027-03-21` | `zkvm-lockstep-replay-formats`, `deterministic-replay-overlays`, `retroachievements-memory-triggers-hardcore` | `#20785`, `#28437`, `#28438` | WFC uses AC-4 arc consistency + minimal Shannon entropy; eliminate cross-ISA seed drift via integer-only entropy tables, `Vec`/`BTreeMap` iteration, pinned `SplitMix64`/`PCG32` or `BLAKE3` coordinate hashing, and macro-layout reachability checks. | Ship shared deterministic PRNG + integer WFC helper crate/package for ROC Arcade daily-seed titles. |
| [`zkvm-lockstep-replay-formats`](topics-concepts/zkvm-lockstep-replay-formats.md) | `topic-concept` | `lane-1` | `Deep Research Complete` (Upgraded) | `2026-12-21` | `2027-03-21` | `deterministic-replay-overlays`, `signed-validators-offline-audit`, `procedural-generation-wfc-seeded-prng-deep`, `wasi-preview2-component-model` | `#28669`, `#28659`, `#28438`, `#28444` | Keep Wasm/Roc lockstep replay (`id.run/v1`) as zero-cost default powering ghost overlays; RISC Zero & SP1 prove RISC-V (not raw Wasm), require GPU/heavy CPU, and suffer ~1,130-cycle paging penalties (LLVM `licm` regressed proving 2.7x/1.7x); reserve zkVMs for spoiler-free puzzles or multi-hour runs. | Benchmark `score-verifier.mjs` CPU ceiling on `workerd` to set automatic queue-offload threshold. |
| [`ruffle-flash-wasm-preservation-runtime`](software-tools/ruffle-flash-wasm-preservation-runtime.md) | `software-tool` | `lane-1` | `Starter Draft — Pending Dedicated Research Run` | `2026-12-21` | `2027-03-21` | `playdate-pulp-1bit-handheld-architecture`, `ux-mobile-accessibility` | `#20785`, `#28437` | Rust/Wasm Flash preservation runtime (`wgpu`/WebGL2/Canvas2D) as precedent for 5+ year runnable arcade archives. | Needs AVM1/AVM2 Wasm benchmarks and mobile Safari `wgpu` fallback analysis. |
| [`game-audio-tracker-mod-xm-sf2-synthesis`](topics-concepts/game-audio-tracker-mod-xm-sf2-synthesis.md) | `topic-concept` | `lane-1` | `Starter Draft — Pending Dedicated Research Run` | `2026-12-21` | `2027-03-21` | `playdate-pulp-1bit-handheld-architecture`, `mml-webaudio-chiptune` | `#20785`, `#28437` | `MOD`/`XM`/`IT` trackers & procedural foley deliver full arcade soundtracks in 10–100 KB vs multi-MB MP3s. | Needs `libopenmpt` Wasm vs pure-Rust `AudioWorklet` mixer size/CPU comparison. |
| [`retroachievements-memory-triggers-hardcore`](protocols-standards/retroachievements-memory-triggers-hardcore.md) | `protocol-standard` | `lane-1` | `Starter Draft — Pending Dedicated Research Run` | `2026-12-21` | `2027-03-21` | `procedural-generation-wfc-seeded-prng-deep`, `zkvm-lockstep-replay-formats`, `signed-validators-offline-audit` | `#20785`, `#28437`, `#28444` | Declarative `rcheevos` memory triggers & Hardcore save-state lockout vs server-replayed `id.run/v1` validators. | Needs declarative achievement-trigger schema proposal over pure `id` state structs. |
