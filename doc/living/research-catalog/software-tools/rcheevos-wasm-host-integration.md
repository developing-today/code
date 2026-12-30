# Embedding `rcheevos` in Wasm & Roc/Rust Arcade Hosts

- **Slug**: `rcheevos-wasm-host-integration`
- **Category**: `software-tools`
- **Lane**: `lane-1` (`games-and-engines`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`, `#28437`
- **Related Items**:
  - [RetroAchievements (`rcheevos`) Memory Triggers & Verification](../protocols-standards/retroachievements-rcheevos-memory-triggers-verification.md)
  - [`id-run-v1` Deterministic Run Verification](../protocols-standards/id-run-v1.md)
  - [`id-leaderboard-v1` Leaderboard Protocol](../protocols-standards/id-leaderboard-v1.md)

## Overview

Because [`RetroAchievements/rcheevos`](https://github.com/RetroAchievements/rcheevos) is written in portable C99 with zero built-in OS I/O (all memory peeks, file reads, and HTTP requests flow through host callbacks), it can be embedded directly into **WebAssembly (`wasm32`)**, **Rust**, and **Roc native/Wasm hosts** to drive declarative achievements, live challenge trackers, and rich presence.

## Initial Takeaways & Open Questions

- **Minimal Wasm Footprint**: Compiling `rcheevos` with `RC_HASH_NO_DISC`, `RC_HASH_NO_ZIP`, and `RC_HASH_NO_ENCRYPTED` ([rcheevos releases](https://github.com/RetroAchievements/rcheevos/releases)) trims unneeded archive/disc parsers for lightweight browser arcade hosts.
- **Clean Separation from Game Code**: Exposing a flat, versioned, little-endian `StateView` struct from a Roc Arcade game lets `rcheevos` (or a compatible Rust evaluator) run externally on every deterministic tick without coupling achievement rules into the game's core loop.
- **Next Deep-Research Questions**:
  1. Measure exact `wasm32` binary size and per-frame microsecond overhead for evaluating 50–100 triggers in a browser worker.
  2. Design a safe Rust FFI wrapper (or pure-Rust subset) that validates trigger definitions before execution and pairs client-side unlocks with `id-run-v1` replay proofs.
  3. Define how custom self-hosted `rc_api_*_hosted` endpoints could bridge RetroAchievements-compatible UIs with `id-leaderboard-v1`.
