# `Ymir` (`ymir-emu/Ymir`, `v0.3.1`–`v0.4.3`, Dec 2026): From-Scratch GPLv3 Sega Saturn Emulator with D3D12 HW VDP1/VDP2, Vulkan (`volk`), Threaded SCSP, >96% Compatibility, and ROC Arcade Lessons

- **Lane**: Research Library Lane 1 — Games & Engines
- **Batch**: `research-library-lane1-b093-v1`
- **Date**: 2026-12-26
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Sources**:
  - [`ymir-emu/Ymir` GitHub Releases (`v0.3.1`–`v0.4.3` & `v0.4.4-dev`)](https://github.com/ymir-emu/Ymir/releases) (May–Dec 2026)
  - [`ymir-emu/Ymir` Troubleshooting & Performance Tuning Guide (`TROUBLESHOOTING.md`)](https://github.com/ymir-emu/Ymir/blob/main/TROUBLESHOOTING.md)
  - [FreeBSD Ports `emulators/Ymir` (`freshports.org/emulators/Ymir`)](https://www.freshports.org/emulators/Ymir) (updated Dec 15, 2026 to `v0.4.3`)

## 1. Executive Summary

[`Ymir`](https://github.com/ymir-emu/Ymir/releases) (created by `StrikerX3`, dual-architecture x86-64/ARM64, GPLv3) is a from-scratch C++ Sega Saturn emulator first released in 2025 that rapidly progressed across 2026 (`v0.3.1` through `v0.4.3`, Dec 14, 2026) to become a leading open-source challenger to Mednafen/Beetle Saturn, Kronos, and SSF.

Across its 2026 releases, `Ymir` crossed **96% tested Saturn library compatibility**, transitioned off SDL Renderer-only graphics onto **Direct3D 12** (with software-parity hardware-accelerated VDP1/VDP2 rendering), **Metal**, and **Vulkan** (dynamically loaded via `volk` in `v0.4.3`), and introduced optional multi-threaded SCSP/VDP1/VDP2/deinterlace execution alongside a **1-minute rewind buffer**, save states, low-level CD Block emulation, and an integrated multi-chip debugger.

For the **ROC Arcade Catalog (`#28437`)**, `Ymir` is a high-signal architectural case study in five areas:

1. **Test-ROM-Driven Accuracy & Retiring GameDB Hacks**: Iterative hardware verification (guided by `@celeriyacon`'s test ROMs) lets `Ymir` steadily delete per-game GameDB hacks as core SH-2/VDP/SCSP/CD Block accuracy improves.
2. **Pragmatic Bus-Arbitration Trade-Off**: Explicitly documents why full dual-SH-2 bus contention/arbitration is deferred for performance, and how a targeted GameDB MSH2-stall flag unblocked 20+ titles at zero runtime cost.
3. **Accuracy-Parity GPU Acceleration**: Demonstrates offloading complex 2D/quad VDP1 + multi-layer VDP2 compositing to Direct3D 12 without sacrificing software-renderer fidelity.
4. **Lightgun & Peripheral Fidelity**: Stabilized Virtua Gun support by coordinating SMPC, VDP2, display cursor confinement, and intentional hardware-accurate read jitter for finicky titles.
5. **Cross-Platform Packaging & Dynamic Loader Hygiene**: Offers concrete lessons on dynamic Vulkan loading (`volk`), AVX2 vs. SSE2 + ARM64 NEON release splits, macOS deployment-target drift, and Flatpak/SteamOS filesystem permissions.

## 2. 2026 Release Evolution (`v0.3.1` -> `v0.4.3`)

| Release      | Date         | Key Architectural & Compatibility Milestones                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------ | ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.3.1`** | May 3, 2026  | Major VDP2 software-renderer micro-optimizations (specialized rotation coefficient loops, SIMD-friendly inner loops, 32-bit bit-packed pattern data, combined-key layer sorting), yielding up to **40% higher performance** on graphics-heavy titles (author-reported full speed on _Virtua Fighter 2_ / _Last Bronx_ on i7-2600K; faster than Mednafen, Kronos, and Yaba Sanshiro in tested titles). Added VDP2 Priority Stack debugger overlay and CUE `PREGAP`/`POSTGAP` fixes. |
| **`v0.3.2`** | Jun 21, 2026 | Pushed compatibility **above 94%** (surpassing Kronos). Added **threaded SCSP + sound CPU** (up to 25% speedup), dual-instruction **SH-2 fetch stage** (halving interpreter memory accesses, +10–15% CPU-heavy boost; _Grandia_ FMVs >200 fps), SH-2 clock factor (`25%`–`500%`), and a **CD Block partition debugger** that uncovered duplicate-sector and backward-jump HLE bugs affecting 20+ titles.                                                                           |
| **`v0.3.3`** | Jun 21, 2026 | Implemented **VDP2 color gradation** (matching RetroTink 4K real-hardware capture in _Saturn Bomberman_'s Egg Birdon boss arena), fixed _Akumajou Dracula X_ boot regression (`#904`), and improved Asia NTSC (Korea/Taiwan) IPL ROM autodetection.                                                                                                                                                                                                                                |
| **`v0.4.0`** | Oct 17, 2026 | Added **Direct3D 12** and **Metal** backends, introducing **hardware-accelerated VDP1/VDP2 rendering on D3D12** with software-renderer accuracy parity. Promoted **Virtua Gun** to stable. Reached **94.4%** library compatibility and +10% faster SCSP threading vs. `v0.3.3`. Lowered macOS minimum from 15 (Sequoia) back to **macOS 12 (Monterey)**. Added OGG/MP3 audio track support in CUE loader for homebrew.                                                             |
| **`v0.4.1`** | Oct 18, 2026 | Fixed Windows ARM64 startup crash caused by a DXC build issue.                                                                                                                                                                                                                                                                                                                                                                                                                     |
| **`v0.4.2`** | Dec 13, 2026 | Added **Vulkan backend** (`#937`, `@Wunkolo`; software VDP rendering initially). Added GameDB **MSH2-stall flag** to fix 20+ non-booting dual-SH-2 race titles, pushing compatibility **over 96%**. Fixed _Die Hard Arcade_ CD Block HLE busy-state black screen (`#975`), _Shining the Holy Ark_ VDP1 distorted-quad clipping slowdown (`#922`), and _Clockwork Knight 2_ VDP2 `TVSTAT.VBLANK` FMV freeze.                                                                        |
| **`v0.4.3`** | Dec 14, 2026 | Dynamically loaded Vulkan (`volk`, `#983`) to fix crashes on systems lacking a Vulkan runtime DLL/library; fixed inverted VDP1 degenerate-quad checks and user/system clipping coordinate bit widths.                                                                                                                                                                                                                                                                              |

## 3. Architecture, Performance & Design Trade-Offs

### 3.1 Saturn Multi-Chip Complexity & Threading Model

The Sega Saturn pairs two Hitachi SH-2 CPUs (Master and Slave) on a shared bus with High Work RAM, the DCC (SMPC, Low Work RAM, IPL ROM, backup RAM), and the SCU (DMA, DSP, VDP1 quad/sprite processor, VDP2 multi-layer background/rotation compositor, SCSP 32-channel sound chip + M68K sound CPU, and CD Block).

`Ymir` keeps single-threaded determinism as its baseline while offering opt-in subsystem threading in [`TROUBLESHOOTING.md`](https://github.com/ymir-emu/Ymir/blob/main/TROUBLESHOOTING.md):

- **Threaded SCSP & M68K Sound CPU** (plus configurable audio step granularity down to `32 slots` / 1 sample).
- **Threaded VDP1 & VDP2 Renderers** plus a **dedicated deinterlace thread** for high-resolution interlaced titles.
- **Direct3D 12 Hardware-Accelerated VDP1/VDP2** (`v0.4.0+`) offloading pixel-accurate VDP rasterization to the GPU, with Metal and Vulkan acceleration planned.
- **Host Hardware Baseline**: Author guidance targets ~1500+ single-thread CPUBenchmark minimum (`2000+` recommended) and a quad-core+ CPU for threaded VDP1/VDP2, threaded deinterlace, and the 1-minute rewind buffer.

### 3.2 Dual-SH-2 Bus Contention vs. Pragmatic GameDB Flags

On real hardware, Master and Slave SH-2s contend for the shared bus via bus arbitration. Emulating cycle-level bus arbitration incurs heavy overhead, so `Ymir` intentionally omits it by default. For ~20+ commercial games whose startup code lacked explicit synchronization between Master and Slave SH-2s (causing the Master SH-2 to spin indefinitely waiting on work the Slave SH-2 missed), `v0.4.2` introduced a per-game GameDB flag that stalls the Master SH-2 whenever the Slave SH-2 is woken/signaled—resolving all 20+ titles with zero runtime penalty while deferring full bus arbitration to a future release.

Crucially, `Ymir`'s internal GameDB also tracks mandatory cartridge peripherals (DRAM expansion cartridges for Capcom/SNK fighters; ROM cartridges for _King of Fighters '95_ and _Ultraman_) and **retires** hacks whenever core accuracy catches up (as seen in `v0.4.0`, where 6 game-specific hacks were removed).

### 3.3 Disc Formats, Save States & Stability Contracts

- **Disc Support**: CHD, BIN/CUE (including homebrew OGG/MP3 tracks), IMG/CCD, MDF/MDS, and ISO, with both fast HLE and optional cycle-heavier LLE CD Block modes (note: Saturn BIOS is required and not bundled).
- **Save-State Versioning**: `Ymir` enforces a clear compatibility boundary—save states are guaranteed compatible across stable numbered releases (`v0.4.x`), whereas rolling CI builds (`v0.4.4-dev+*`) may change save-state formats without notice.
- **Virtua Gun Lightgun Modeling**: `v0.4.0` demonstrated that accurate lightgun emulation spans SMPC timing, VDP2 shot/reload offsets, frontend cursor confinement, and even small synthetic read jitter to satisfy hardware-expectant games (_Death Crimson_).

## 4. Platform Packaging, Failure Modes & License Boundary

| Area                      | Verified `Ymir` Detail (`v0.4.3`)                                                                                                                                                                                                                        | Implication for `developing-today/code` & ROC Arcade                                                                                                                               |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **License**               | **GPLv3** (`ymir-emu/Ymir`)                                                                                                                                                                                                                              | Strong copyleft boundary: use as an external emulator target (e.g., via Batocera/ES-DE/RomM) or architectural reference; do **not** link into MIT/Apache ROC Arcade host crates.   |
| **Graphics Loader**       | `v0.4.2` hard-linked Vulkan and crashed on non-Vulkan hosts; `v0.4.3` switched to dynamic loading via `volk` (`#983`).                                                                                                                                   | ROC Arcade native hosts supporting multiple GPU backends (`wgpu`, SDL3 GPU, Vulkan) must always dynamically probe/load Vulkan rather than hard-linking `libvulkan`/`vulkan-1.dll`. |
| **CPU ISA Splits**        | Ships `x86_64-AVX2` + `x86_64-SSE2` and `AArch64-NEON` across Windows, Linux, macOS, and FreeBSD Ports (`SDL3` file dialogs via `zenity`).                                                                                                               | Good blueprint for ROC Arcade native release matrices (AVX2 default with SSE2 fallback for older x64 hardware; first-class ARM64 NEON).                                            |
| **Sandboxed Packaging**   | Flatpak/SteamOS Discover builds fail to load multi-file disc images (`BIN/CUE`) unless granted host filesystem access; macOS builds use ad-hoc signing; GitHub runner upgrades silently bumped macOS floor to 15/26 until explicitly pinned to macOS 12. | Always pin `MACOSX_DEPLOYMENT_TARGET` explicitly in CI and test Flatpak/sandbox multi-file asset access (`CUE`+`BIN` or cartridge sidecars).                                       |
| **Android / Wasm Status** | Desktop-only (Windows, macOS, Linux, FreeBSD); no official Android or Wasm target yet.                                                                                                                                                                   | For Android/Wasm handheld or browser targets, pair ROC Arcade's own pure-Wasm/native hosts with existing Android Saturn options until `Ymir` adds mobile/Vulkan-HW support.        |

## 5. Actionable Ideas for ROC Arcade (`#28437`)

1. **Self-Retiring Quirk / GameDB Registry Pattern**: Adopt `Ymir`'s pattern of keeping a structured, versioned metadata database for cartridge capabilities/quirks where each workaround links to a tracking issue and is explicitly removed once hardware/host test-suite passes make it obsolete.
2. **Dynamic GPU Backend Probing Gate**: Add a CI smoke test for ROC Arcade native hosts verifying graceful fallback when Vulkan libraries are absent (preventing `Ymir v0.4.2`-style startup crashes).
3. **Explicit Stable-vs-Nightly Save-State Contract**: Mirror `Ymir`'s unambiguous policy—lock save-state/rewind schema compatibility on numbered ROC Arcade host releases while tagging nightly/dev snapshots with a volatile header so users are warned before upgrading.
4. **Subsystem-Level Debugger Overlays**: `Ymir`'s CD Block partition viewer and VDP2 priority-stack overlay caught bugs in minutes that had persisted for months; prioritize lightweight visual state inspectors (tilemap layer stack, sprite budget, audio channel mixer) in ROC Arcade's developer host.

## 6. Related Research Catalog Entries

- [`ares` v144 to v148 (2025–2026) Refresh: SDL3 Default, CHD, C++20, `paraLLEl-RDP`, and Windows ARM64 Preservation (2026)](./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)
- [`Flycast` v2.5 to v2.7 (2025–2026): Dreamcast, NAOMI Multiscreen, GGPO Battle Cable, and DCNet (2026)](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)
- [Sega Model 2, Model 3, and NAOMI 3D Arcade Hardware (2026)](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
- [`DuckStation` (2024–2026): PSX PGXP, Multiarch JIT, Run-Ahead, and PolyForm/CC Licensing (`QuackStation` Fork) (2026)](./duckstation-2024-2026-psx-pgxp-multiarch-jit-runahead-and-polyform-cc-licensing-quackstation-fork-2026.md)
- [Batocera Linux v43 (Glasswing) to v44 (Malachite): Wayland `labwc`, Lightguns, and Cabinet Appliance Architecture for ROC Arcade (2026)](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
