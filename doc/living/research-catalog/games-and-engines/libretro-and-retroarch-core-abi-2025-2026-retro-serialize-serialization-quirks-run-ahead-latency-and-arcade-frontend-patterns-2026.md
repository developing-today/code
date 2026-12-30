---
slug: libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026
title: "libretro & RetroArch Core ABI (2025–2026): retro_serialize / RETRO_SERIALIZATION_QUIRK, Run-Ahead Frame-Latency Elimination & Multi-Core Caveats for ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - libretro-run-ahead-and-serialization-quirk-flags-for-roc-arcade-abi.md
  - ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md
---

# `libretro` & `RetroArch` Core ABI (2025–2026): `retro_serialize` / `RETRO_SERIALIZATION_QUIRK`, Run-Ahead Frame-Latency Elimination & Multi-Core Caveats for `ROC Arcade`

## Summary

Powering **`RetroArch`** across desktop, mobile, handhelds, and consoles, the **`libretro` C ABI** (`libretro.h`) remains the definitive reference design for decoupling deterministic game/emulator **cores** from platform **frontends**—explicitly modeling state-serialization contracts (`retro_serialize`, `retro_unserialize`, and **`RETRO_SERIALIZATION_QUIRK`** capability flags) so the frontend can deliver **rewind**, **rollback netplay**, and **Run-Ahead** latency elimination (speculatively stepping 1–2 frames ahead with current input and restoring state to erase internal game-loop lag) without per-game custom code.

## Architecture & Evolution

- **Strict Core/Frontend Split (`libretro.h`)**:
  - A `libretro` core exposes frame-step, input-poll, video/audio callback, and fixed-size state serialization (`retro_serialize` / `retro_unserialize`) functions; the frontend owns windowing, audio output, CRT/Slang shaders, controller remapping, and latency controls (`Run-Ahead` + `Frame Delay`, grouped under OSD `"Latency"` statistics in `RetroArch`).
- **Explicit Serialization Quirk Negotiation (`RETRO_SERIALIZATION_QUIRK`)**:
  - Rather than assuming every core has clean, deterministic, fixed-size save states, `libretro.h` lets cores declare serialization quirks (e.g., incomplete/non-deterministic states or variable size) so frontends automatically disable unsafe features like Run-Ahead or rollback netplay when a core cannot guarantee determinism.

## Design Trade-Offs & Failure Modes

- **Multi-Core / Async Run-Ahead Breakage**: As documented by `mgba-splitscreen` (`RETROARCH_CORE.md`), **Run-Ahead interacts badly with multi-core or split-instance cores** that violate fast single-threaded deterministic serialization—forcing frontends to gate Run-Ahead behind explicit core capability flags.
- **C ABI Safety vs. Wasm Sandboxing**: Native `.so`/`.dll` `libretro` cores run unsandboxed in the frontend's address space—whereas `ROC Arcade` can adopt `libretro`'s clean frame/serialization capability contract _inside_ a memory-safe WebAssembly sandbox!

## Cross-Platform, Wasm & Android Implications

- Proves that one tiny core ABI can target Linux, Windows, macOS, Android, OpenBSD, and Wasm frontends simultaneously when I/O, shaders, and latency compensation live strictly in the host shell.

## Concrete Relevance to `developing-today/code`

- **`ROC Arcade` (`#28437`) Cartridge ABI**: Adopt **[`libretro`-style `SERIALIZATION_QUIRK` capability flags & optional Run-Ahead latency compensation in the `ROC Arcade` cartridge ABI](libretro-run-ahead-and-serialization-quirk-flags-for-roc-arcade-abi.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `libretro.h` `retro_serialize` / `retro_unserialize` / `RETRO_SERIALIZATION_QUIRK` and run-ahead comments, `RetroArch` OSD `"Latency"` grouping of Run-Ahead and Frame Delay (`CHANGES.md`), and multi-core Run-Ahead incompatibility (`mgba-splitscreen/RETROARCH_CORE.md`) are verified directly from `github.com/libretro/RetroArch` and `libretro.com`.

## Primary Citations

- [GitHub — `libretro/RetroArch`: `libretro.h` (`retro_serialize`, `RETRO_SERIALIZATION_QUIRK`, Run-Ahead)](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h)
- [GitHub — `libretro/RetroArch`: `CHANGES.md` (OSD `Latency`: Run-Ahead & Frame Delay)](https://github.com/libretro/RetroArch/blob/master/CHANGES.md)
- [GitHub — `mgba-splitscreen`: `RETROARCH_CORE.md` (Run-Ahead vs. Multi-Core Caveats)](https://github.com/Spuds0588/mgba-splitscreen/blob/master/mgba-splitscreen/RETROARCH_CORE.md)
- [Libretro Official Site — Cross-Platform Frontend/Core API](https://www.libretro.com/)
