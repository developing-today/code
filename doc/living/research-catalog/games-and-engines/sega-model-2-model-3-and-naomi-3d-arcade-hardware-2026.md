# Sega Model 1/2/3 & NAOMI 3D Arcade Hardware & Preservation (2026)

- **Slug**: `sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026`
- **Category**: Retro & Classic 3D Arcade Hardware
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Sega Model & NAOMI Cabinet Linking & Multiscreen Contracts Starter](./sega-model-naomi-cabinet-linking-and-multiscreen-contracts-for-roc-arcade-starter.md)
  - [Neo Geo MVS/AES & Capcom CPS-1/CPS-2 Arcade Hardware (2026)](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
  - [DragonRuby GTK & Heaps.io 2D Arcade Engines (2026)](./dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Sega's 1990s 3D arcade lineage—**Model 2** (1993), **Model 3** (1996–1999), and **NAOMI / NAOMI 2** (1998–2009)—defined the 60 Hz texture-mapped 3D arcade contract: locked frame pacing, deterministic cabinet-to-cabinet fiber/serial linking, force-feedback steering boards, and multiscreen cockpit displays. In **late 2026**, preservation crossed two major milestones: **Supermodel `v0.4`** (October 30–December 18, 2026) expanded beyond Model 3 to emulate **Sega Model 1 and Model 2 (2A, 2B, 2C; ~90 MAME romsets)** in one open-source C++/SDL2/OpenGL codebase ([trzy/Supermodel](https://github.com/trzy/supermodel), [OmniRetro Supermodel v0.4](https://omniretro.com/en/emulators/supermodel-model-1-model-2-arcade-machine/)), while **Flycast `v2.6`–`v2.7`** (January–August 2026) delivered **NAOMI multiscreen** support, mobile OpenGL ES per-pixel rendering, Battle Cable match-code servers, and Android VMU Auto Backup ([flyinghead/flycast Releases](https://github.com/flyinghead/flycast/releases)).

## 2. Hardware Architecture & Contracts

| Platform                        | Era       | Main CPU                                                    | 3D Geometry / Rasterizer                                            | Signature Arcade Contracts                                                                                                                          |
| ------------------------------- | --------- | ----------------------------------------------------------- | ------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Sega Model 2** (2A/2B/2C)     | 1993–1998 | Intel i960-KB @ 25 MHz (+ 68000 @ 10 MHz audio)             | Custom Fujitsu DSP + Lockheed Martin / GE texture-mapped rasterizer | Locked 60 Hz flat/texture-mapped 3D, Daytona USA cabinet link & lamp outputs, force-feedback wheel board                                            |
| **Sega Model 3** (Step 1.0–2.1) | 1996–1999 | IBM/Motorola PowerPC 603 @ 66–100 MHz (+ 2× 68000 @ 12 MHz) | Dual Lockheed Martin **Real3D PRO-1000**                            | Hardware trilinear filtering, specular/env-mapping, 60 Hz Virtua Fighter 3 / Daytona USA 2 / Sega Rally 2                                           |
| **Sega NAOMI / NAOMI 2**        | 1998–2009 | Hitachi **SH-4** (32-bit RISC)                              | NEC/VideoLogic **PowerVR2** (CLX2 tile-based deferred renderer)     | Dreamcast-compatible architecture with doubled RAM, ROM carts / GD-ROM / NetDIMM, multiscreen & multiboard (F355, Airline Pilot), RFID/card readers |

## 3. Modern Preservation State (Late 2026)

### 3.1 Supermodel `v0.4` (Model 1 + Model 2 + Model 3)

- **Unified Model-Series Emulation**: Between October 30 and November 6, 2026 (latest `v0.4-20261218-git-1e71a77`), Supermodel bumped from `0.3a` to `v0.4` and added Sega Model 1 and Model 2 (2A/2B/2C, ~90 MAME romsets) alongside Model 3 ([trzy/Supermodel](https://github.com/trzy/supermodel), [OmniRetro](https://omniretro.com/en/emulators/supermodel-model-1-model-2-arcade-machine/)).
- **Cabinet I/O & Netplay**: Ships built-in low-latency network play by default, widescreen hacks, Virtua Cop off-screen reload lightgun support, authentic Model 2 force-feedback steering wheel board emulation, and cabinet lamp outputs (e.g., Daytona USA). Integrated into RetroBat 8.4 (while Batocera 44 still defaults to SM2-Emu pending update).

### 3.2 Flycast `v2.5`–`v2.7` (Dreamcast, NAOMI, NAOMI 2, Atomiswave, SystemSP)

- **`v2.7` (August 19, 2026)**: Added frame-rate detection and pacing, **NAOMI multiscreen** (_Airline Pilot_, _Sega Strike Fighter_, _Derby Owners Club_), improved modem emulation, DreamPicoPort/DreamPotato support, and Android Google Auto Backup for VMU/NVM ([Flycast Releases](https://github.com/flyinghead/flycast/releases)).
- **`v2.6` (January 10, 2026)**: Added per-pixel rendering via OpenGL ES on mobile (fixing Mali GPU glitches), Battle Cable match-code server (_F355_, _Virtual-On Oratorio Tangram_), integer scaling + filter selection, and dropped iOS support.
- **`v2.5` (May 7, 2025) & Earlier**: Added **DCNet** (free VPN with 30 game servers), zero-latency GD-ROM arcade load times, GGPO rollback netplay (`v1.3`), Force Feedback (`v2.4`), RetroAchievements (`v2.4`), and RFID/hopper I/O (`v2.2`–`v2.3`).

## 4. Trade-Offs, Failure Modes & Preservation Gaps

- **Undocumented Proprietary Silicon**: No public hardware manuals exist for Model 3's Real3D PRO-1000; Supermodel's accuracy relies entirely on clean-room reverse engineering.
- **Model 1/2 Maturity in Supermodel `v0.4`**: Model 1/2 support landed in Nov 2026 and still has early-stage ergonomics (e.g., save states triggered via keyboard only; MAME romset version sensitivity).
- **Order-Independent Transparency (PowerVR2)**: NAOMI's tile-based deferred PowerVR2 requires per-pixel sorting on modern GPUs (`v2.6` OpenGL ES / Vulkan per-pixel mode) to avoid alpha-sorting glitches on mobile Mali/Adreno GPUs.

## 5. Cross-Platform, Wasm & Android Implications

- **Android**: Flycast `v2.7` ships a 34.6 MB signed `.apk` with Vulkan/OpenGL ES per-pixel rendering, gamepad rumble, custom Adreno drivers, and Android Auto Backup for saves.
- **Static Recompilation Trend**: Community native PC recompilation efforts (e.g., _Virtua Fighter_ / _Virtua Fighter 3_ recomp projects noted in late 2026) complement cycle/HLE emulation for zero-overhead 60+ Hz playback ([OmniRetro](https://omniretro.com/en/emulators/supermodel-model-1-model-2-arcade-machine/)).

## 6. Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

- **First-Class Cabinet I/O & Multi-Viewport Contracts**: ROC Arcade's host ABI can model optional peripheral outputs (force-feedback rumble/torque, cabinet lamp/LED state, lightgun off-screen reload, and multi-viewport / split-screen sync) cleanly as typed host effects rather than ad-hoc platform hacks.
- **Deterministic Netplay & Match-Code Rooms**: Flycast's combination of GGPO rollback (`v1.3`) + lightweight Battle Cable match-code servers (`v2.6`) maps directly onto `id`/Iroh match-code lobby rooms for ROC Arcade multiplayer cartridges.

## 7. Verification & Epistemic Notes

- **Verified Facts**: Supermodel `v0.4-20261218-git-1e71a77` Model 1/2/3 dates and features, Flycast `v1.3`–`v2.7` exact release dates/assets/changelogs, and Model 2/3/NAOMI CPU/GPU pairings are verified from GitHub Releases and OmniRetro Dec 2026 coverage.

## Living Roc Host ABI Cross-Reference

ROC Arcade cartridges and host peripheral/effect boundaries under `pkgs/id/` (referenced in Section 6 above) run over host platforms implementing the living Roc host ABI contracts audited at `80dc417aff1d`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
