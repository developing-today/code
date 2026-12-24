# `MesenCE` `2.2.1` Step-Back Debugger & AccuracyCoin Test Harness for ROC Arcade Determinism (2026)

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Batch**: `research-library-lane1-b045-v1`
- **Last Verified**: 2026-12-23
- **Issue References**: `Refs #20785`, `Refs #28437`

## Scope & Motivation

Paired with [Mesen2 -> `MesenCE` (`2.1.0`–`2.2.1`)](./mesen2-to-mesence-210-to-221-2025-2026-community-fork-cycle-accurate-multi-system-debugger-and-gb-link-cable-2026.md), this starter explores adapting MesenCE's developer-experience primitives—**step-back frame/tick debugging**, **History Viewer deterministic input-movie replay**, and a **`MesenTests`/AccuracyCoin-style automated test-cartridge suite**—into the ROC Arcade runtime and CLI.

## Key Questions for `r2` Promotion

1. **Deterministic Input-Movie Format**: Define a compact frame-input + periodic BLAKE3 state-hash movie format compatible with headless CI replay and interactive History Viewer scrubbing.
2. **Step-Back Tick Ring Buffer**: Size keyframe intervals and delta replay so developers can step backward 1 frame (or inspect entity/memory state) inside the ROC Arcade host without noticeable memory bloat.
3. **AccuracyCoin-Style Host Conformance Cart**: Design a self-verifying ROC Arcade conformance cartridge that tests fixed-point math, input polling order, audio tick alignment, and save-state round-trips across Linux, macOS, Android, and Wasm.

## Cross-Links

- **Parent `r2` Deep Dive**: [Mesen2 -> `MesenCE` (`2.1.0`–`2.2.1`, 2025–2026)](./mesen2-to-mesence-210-to-221-2025-2026-community-fork-cycle-accurate-multi-system-debugger-and-gb-link-cable-2026.md)
- **Related Lane 1 Note**: [GGRS BLAKE3 Checksum Desync Harness for ROC Arcade](./ggrs-blake3-checksum-desync-harness-for-roc-arcade.md)
