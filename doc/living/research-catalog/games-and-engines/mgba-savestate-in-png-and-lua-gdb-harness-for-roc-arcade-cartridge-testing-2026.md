# mGBA Savestate-in-PNG & Lua/GDB Harness for ROC Arcade Cartridge Testing

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`, `lane1-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`, `Refs #28437`

## Core Question

How can ROC Arcade (`#28437`) adapt **mGBA's savestate-in-PNG format**, **zero-hard-dependency core split**, and **Lua/GDB debugging hooks** to build portable, visual save-states and automated determinism regression tests?

## Concrete Design Patterns

1. **Savestate-in-PNG Cartridges/Saves**: Store compressed ROC Arcade game-state snapshots inside custom PNG chunks alongside a rendered framebuffer thumbnail—making saves human-browsable in `id` and instantly shareable as a single image file.
2. **State-Load Integrity Tests**: Mirror mGBA `0.10.5`'s _Golden Sun_ savestate fix by adding CI tests that verify read-only cartridge ROM/asset memory hashes remain bit-identical before and after savestate reload.
3. **Headless Scripting Hook**: Expose a minimal Lua/Wasm or JSON-RPC frame-stepping hook so golden-frame and input-replay suites run identically without a GUI.

## Related Research

- Primary deep dive: [mGBA (`0.10.5` -> `0.11`, 2025–2026)](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)
- Companion determinism & ABI docs: [Mesen2 -> `MesenCE` (`2.1.0`–`2.2.1`)](./mesen2-to-mesence-210-to-221-2025-2026-community-fork-cycle-accurate-multi-system-debugger-and-gb-link-cable-2026.md) and [Libretro & RetroArch Core ABI](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)
