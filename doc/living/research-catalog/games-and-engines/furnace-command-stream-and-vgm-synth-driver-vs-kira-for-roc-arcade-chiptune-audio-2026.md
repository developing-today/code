# Furnace Command Stream & VGM Synth Driver vs. Kira for ROC Arcade Chiptune Audio (2026)

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Batch**: `research-library-lane1-b045-v1`
- **Last Verified**: 2026-12-23
- **Issue References**: `Refs #20785`, `Refs #28437`

## Scope & Motivation

Paired with [Furnace Tracker (`v0.6.8`–`v0.6.8.3` & `0.7`)](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md), this starter compares two audio-asset delivery strategies for ROC Arcade cartridges: (a) compact **VGM / Furnace Command Stream** playback via a permissively licensed synth runtime (avoiding Furnace's GPL-2.0 cores) vs. (b) per-channel `.wav`/`.ogg` stems mixed dynamically in Rust via **Kira** beat clocks.

## Key Questions for `r2` Promotion

1. **Cartridge Size vs. CPU Budget**: Compare `.vgm`/Command Stream footprint (tens of KB) + real-time FM/PSG synthesis CPU cost in Wasm/Android against pre-rendered Opus/OGG stems.
2. **Permissive Synth Cores**: Audit BSD/MIT/Apache-2.0 VGM and chip-emulation crates (e.g., `ymfm` bindings, pure-Rust PSG/FM synths) for deterministic rollback audio-state snapshotting.
3. **Rollback & Rewind Safety**: Evaluate how cleanly a chip-register command stream rewinds vs. PCM sample buffers ([ROC Arcade Fixed-Point Determinism & Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)).

## Cross-Links

- **Parent `r2` Deep Dive**: [Furnace Tracker (`v0.6.8`–`v0.6.8.3` & `0.7`, 2025–2026)](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md)
- **Related Lane 1 Notes**:
  - [Kira Rust Expressive Game Audio (2026)](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
  - [ROC Arcade Fixed-Point Determinism & Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)
