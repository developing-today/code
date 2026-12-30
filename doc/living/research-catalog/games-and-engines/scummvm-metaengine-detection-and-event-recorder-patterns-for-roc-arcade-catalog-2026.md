# Starter Synthesis: ScummVM `MetaEngine` Detection & `Event Recorder` Patterns for ROC Arcade Catalog

- **Slug**: `scummvm-metaengine-detection-and-event-recorder-patterns-for-roc-arcade-catalog-2026`
- **Category**: `games-and-engines`
- **Lane**: Lane 1 — Games & Engines
- **Status**: `r1` (starter synthesis)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [ScummVM `2026.1.0`–`2026.4.0` CalVer Deep Dive](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)
  - [MAME `0.285`–`0.289` & FBNeo/Fightcade Preservation](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [Libretro & RetroArch Core ABI](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)

## Key Takeaways

- ScummVM's 25-year longevity across 100+ engines rests on three strict boundaries: **`OSystem`** (platform HAL), **`MetaEngine` + `detection.cpp`** (zero-overhead catalog discovery decoupled from runtime plugin loading), and **`Event Recorder`** (deterministic replay backed by mandatory `RandomSource` registration and `skipRecord` pause isolation).
- **ROC Arcade Catalog (`#28437`) Takeaway**: Standardize a `CartridgeMeta` manifest table (detection, input bindings, extended save capabilities) separate from cartridge execution, require every cartridge to draw randomness from a host-registered `RandomSource`, and expose a `skipRecord` flag for host overlay/pause menus so every game gets deterministic attract-mode demos and CI replay tests for free.

## Open Gaps

- Draft a concrete Roc/Rust `CartridgeMeta` + `EventRecorder` binary format RFC aligned with `doc/roc-arcade-program/REQUIREMENTS.md`.
