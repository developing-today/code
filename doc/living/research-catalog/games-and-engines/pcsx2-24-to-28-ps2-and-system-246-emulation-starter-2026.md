# PCSX2 `2.4`–`2.8.2` (PS2 & Namco System 246/256 Emulation) — Starter Draft

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r1` (Starter Draft)
- **Deep Dive**: [pcsx2-24-to-28-qt6-wayland-gs-shaders-namco-system-246-and-failure-modes-2026.md](./pcsx2-24-to-28-qt6-wayland-gs-shaders-namco-system-246-and-failure-modes-2026.md)
- **Related Program**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`)

## Scope

Quick-start orientation for evaluating PCSX2 (`v2.4.0`–`v2.8.2` stable, `v2.9.241` nightly as of December 2026) as both a modern unified emulator architecture (Qt6, Big Picture Mode, Wayland, RetroAchievements, cross-backend GS shaders) and the upstream foundation for Namco System 246/256 arcade emulation (`PCSX2x6`).

## Key Entry Points

- **Current Releases**: `v2.8.2` stable (2026-09-04) and `v2.9.241` nightly (2026-12-18) ([Latest Emulator Versions Dec 2026](https://retrobezel.com/retro-news/emulators/), [FreeBSD FreshPorts](https://www.freshports.org/emulators/pcsx2/)).
- **Notable `2.4`+ Improvements**: Backported DirectX/OpenGL GS shaders, 16-to-8-bit conversion shader, macro chords, unnecessary draw cancellation, and Vulkan/Wayland/RDNA 4 fixes ([InsertMoreCoins PCSX2 Guide](https://www.insertmorecoins.es/en/pcsx2-playstation-2-emulator-pc/)).
- **Operational Watchouts**: Watch for `v2.2`→`v2.4` performance regressions ([PCSX2 #13338](https://github.com/PCSX2/pcsx2/issues/13338)), `Select+Start` `ShutdownVM` hotkey collisions, and NFS texture-pack flicker requiring local disk or `PrecacheTextureReplacements = true` ([gt3-pcsx2.md](https://github.com/akitaonrails/distrobox-gaming/blob/master/docs/gt3-pcsx2.md)).

## Next Step

Read the full deep dive in [pcsx2-24-to-28-qt6-wayland-gs-shaders-namco-system-246-and-failure-modes-2026.md](./pcsx2-24-to-28-qt6-wayland-gs-shaders-namco-system-246-and-failure-modes-2026.md) for the release matrix, System 246/256 arcade lineage, and cabinet configuration guardrails.
