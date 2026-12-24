---
slug: libretro-run-ahead-and-serialization-quirk-flags-for-roc-arcade-abi
title: "Adopting libretro Serialization-Quirk Capability Flags & Optional Run-Ahead Latency Compensation in ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md
---

# Adopting `libretro` Serialization-Quirk Capability Flags & Optional Run-Ahead Latency Compensation in `ROC Arcade`

## Starter Summary

Applies [`libretro`'s `retro_serialize` / `RETRO_SERIALIZATION_QUIRK` contract and Run-Ahead latency model](libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md) to the `ROC Arcade` (`#28437`) Wasm cartridge ABI.

## Key Questions for `r2` Promotion

1. **Capability Bitmask**: Define `DETERMINISTIC_STATE`, `FIXED_SNAPSHOT_SIZE`, and `SUPPORTS_RUN_AHEAD` flags in the cartridge manifest.
2. **Frame-Budget Ceiling**: Benchmark 1-frame Run-Ahead overhead inside `Wasmi` / `Wasmtime` on low-power ARM handhelds.

## Primary Citations

- [GitHub — `libretro/RetroArch` `libretro.h`](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h)
