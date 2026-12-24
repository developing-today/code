# Starter Draft: Kira Beat Clocks & Mixer vs. `sokol_audio.h` Procedural Synth for `Roc` Arcade

- **Slug**: `kira-beat-clocks-vs-sokol-audio-for-roc-arcade-deterministic-audio-starter`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md`](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md), [`sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md`](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Goal

Compare hosting `Roc` Arcade audio via **Kira** (Rust mixer, beat `Clock`s, `Tween`s, sub-track filters) vs. **`sokol_audio.h`** (raw C99/Zig PCM callback for deterministic chiptune/FM synthesis) across desktop, Android, and Wasm—accounting for Kira's Wasm non-streaming limit and rollback netplay resync.

## Open Questions for `r2` Promotion

1. How should a `Roc` Arcade host expose declarative `Clock` / `Tween` audio commands without breaking deterministic `GGRS` rollback?
2. For Wasm builds, is embedding compact OGG loops in `StaticSoundData::from_cursor` sufficient, or should we pair Kira with a procedural synth `Sound` implementation?
3. What is the real-world Android AAudio/Oboe latency delta between Kira and `sokol_audio.h`?
