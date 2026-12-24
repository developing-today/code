# `miniaudio` `v0.11.26` (C89 Audio Engine, AAudio & Wasm AudioWorklet) — Starter Draft

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r1` (Starter Draft)
- **Deep Dive**: [miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- **Related Program**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`)

## Scope

Quick-start reference for adopting `miniaudio` (`v0.11.22`–`v0.11.26`, public-domain / MIT-0) as a zero-dependency C89 audio backend for native and WebAssembly ROC Arcade hosts.

## Key Entry Points

- **Upstream Changelog**: [miniaudio CHANGES.md](https://github.com/mackron/miniaudio/blob/master/CHANGES.md) (`v0.11.26` released October 31, 2026).
- **Headline Shifts**: Split `miniaudio.c`/`miniaudio.h` transition for `v0.12`, `MA_SOUND_FLAG_LOOPING` replacing `isLooping`, silent underrun padding in `ma_pcm_rb`, AAudio min SDK 27 + rerouting crash fix, PulseAudio `s24_32`/stall fixes, and Emscripten `AudioWorklet` + `ALLOW_MEMORY_GROWTH` fixes.
- **When to Pick `miniaudio` vs. `kira`**: Pick `miniaudio` for minimal C/Zig/Roc FFI hosts needing direct OS backend coverage; pick [Kira](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md) when building a Rust engine that needs musical clocks and tweens.

## Next Step

Read the full deep dive in [miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md) for the complete version matrix, concurrency/teardown findings, and platform notes.
