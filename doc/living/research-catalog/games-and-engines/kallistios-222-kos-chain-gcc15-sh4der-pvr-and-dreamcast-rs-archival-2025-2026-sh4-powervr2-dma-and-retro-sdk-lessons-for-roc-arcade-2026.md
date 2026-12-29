# KallistiOS 2.2.1–2.2.2, `kos-chain` (GCC 15.2.0), `SH4DER-PVR` & `SH4ZAM`, and `dreamcast-rs` Archival (2025–2026): SH-4 / PowerVR2 DMA and Retro SDK Lessons for ROC Arcade

- **Catalog lane**: Games & Engines (`research-library-lane1`)
- **Batch**: `research-library-lane1-b157-v1`
- **Researched**: 2026-12-28
- **Tracking references**: `Refs #20785`, `Refs #28437`
- **Status**: Living research catalog entry (2025–2026 verified baseline)

## Executive Summary

Between September 2025 and December 2026, the open-source Sega Dreamcast / NAOMI homebrew ecosystem underwent a clear consolidation around **C/C++23 via KallistiOS (`v2.2.x`) and `kos-chain` (`GCC 15.2.0`)**, while experimental out-of-tree Rust-on-SH-4 tooling (`dreamcast-rs`) was formally archived on August 5, 2026. At the same time, real-hardware rendering pipelines such as **`SH4DER-PVR`** (December 14, 2026) and **`SH4ZAM 0.11.0`** published concrete console-measured DMA and vertex-submission budgets on fixed-function PowerVR2 hardware, and **`Flycast v2.7`** (August 19, 2026) expanded Dreamcast/NAOMI testing with DCNet, a 32 MB RAM mode, SH-4 clock scaling, and NetDIMM 3.7 HLE.

For **ROC Arcade (`#28437`)**, this 2025–2026 snapshot delivers three high-leverage architectural lessons:

1. **Toolchain longevity beats out-of-tree compiler forks**: Targets without an upstream LLVM backend (like SuperH SH-4) incur unsustainable maintenance drag when pursued via forked `rustc_codegen_gcc` + `libc` stacks, as demonstrated by the August 2026 archival of `dreamcast-rs`.
2. **Explicit submission & DMA budgets unlock fixed-function hardware**: Measuring per-vertex submission nanoseconds (`228 ns/vtx` vs. `159 ns/vtx`) and asymmetric bus bandwidth (`498 MB/s` RAM→VRAM vs. `37 MB/s` background VRAM→RAM DMA) exposes where CPU-GPU handoff actually bottlenecks.
3. **Paired SDK + preservation-emulator test loops**: Combining `kos-chain` / KallistiOS `2.2.2` builds with `Flycast v2.7` and `BizHawk` Waterbox determinism gives ROC Arcade a concrete template for dual-target (real-hardware + deterministic emulator) verification.

## 1. KallistiOS `2.2.1`–`2.2.2` and `kos-chain` (`GCC 15.2.0`) Baseline

KallistiOS (KOS) remains the primary open-source operating system and hardware SDK for Sega Dreamcast (Hitachi SH-4 200 MHz CPU, NEC/VideoLogic PowerVR2 CLX2 tile-based deferred renderer, and ARM7DI AICA audio co-processor), with direct architectural overlap with Sega NAOMI arcade hardware.

| Component                                      | Verified Version / Date | Key Changes & Capabilities                                                                                                                                                   | Primary Source                                                                                                                                                                               |
| :--------------------------------------------- | :---------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **KallistiOS `2.2.1`**                         | Sep 23, 2025            | Stable `v2.2.x` release line update on SourceForge / GitHub `v2.2.x` branch                                                                                                  | [SourceForge CADCDev Files](https://sourceforge.net/projects/cadcdev/files/kallistios/)                                                                                                      |
| **KallistiOS `2.2.2`**                         | Apr 18, 2026            | Current `v2.2.x` stable archive (`KallistiOS-2.2.2.tar.gz` / `.zip`, 26.9 MB); recommended clone via `git clone https://github.com/KallistiOS/KallistiOS.git -b v2.2.x`      | [SourceForge CADCDev Files](https://sourceforge.net/projects/cadcdev/files/kallistios/), [Dreamcast Wiki Getting Started](https://dreamcast.wiki/Getting_Started_with_Dreamcast_development) |
| **`kos-chain` (KallistiOS Toolchain Builder)** | Feb 7, 2026             | Renamed to **KallistiOS Toolchain Builder**, relocated to `utils/kos-chain`, and stabilized **GCC `15.2.0`** for `sh-elf` (SH-4) and `arm-eabi` (AICA ARM7) cross-toolchains | [kos-chain CHANGELOG](https://kos-docs.dreamcast.wiki/md_utils_2kos-chain_2doc_2CHANGELOG.html)                                                                                              |
| **`kos-ports`**                                | Rolling (2025–2026)     | Curated ported C/C++ library tree integrated directly with KOS environment Makefiles                                                                                         | [KallistiOS/kos-ports](https://github.com/KallistiOS/kos-ports)                                                                                                                              |
| **DreamShell `4.0.2`**                         | Jun 6, 2025             | Updated KOS + GCC `15.1` with LTO (~2 KB smaller core binary), SCI-SPI SD card support, and GDI custom LBA/TOC handling                                                      | [DC-SWAT DreamShell 4.0.2](http://www.dc-swat.ru/blog/dreamshell/1144.html)                                                                                                                  |

### Why `kos-chain` Relocation & GCC `15.2.0` Matter

- **Single-source reproducible cross-toolchains**: Moving `kos-chain` into `utils/kos-chain` as the KallistiOS Toolchain Builder centralizes both the SH-4 (`sh-elf`) main CPU compiler and the ARM7 (`arm-eabi`) AICA sound-driver compiler under one versioned build profile.
- **Modern C/C++ optimization on 1998 silicon**: Upgrading the baseline to GCC `15.2.0` (following DreamShell `4.0.2`'s early GCC `15.1` + LTO validation) gives homebrew authors modern C++23, improved LTO code-size reductions, and maintained SH-4 codegen without relying on patched, abandoned compiler forks.

## 2. `SH4DER-PVR` & `SH4ZAM 0.11.0`: Real-Hardware PowerVR2 & DMA Benchmarks

On December 14, 2026, **`SH4DER-PVR`** ([JiltedValkyrie/SH4DER-PVR](https://github.com/JiltedValkyrie/SH4DER-PVR)) demonstrated a software SH-4 + PowerVR2 multi-pass compositing pipeline running on KallistiOS—implementing shadow maps, normal-map blend passes, planar reflections, and soft character shadows on fixed-function hardware that lacks programmable pixel shaders. It builds alongside **`SH4ZAM 0.11.0`** (MIT-licensed SH-4 SIMD/math acceleration library by Falco Girgis).

> **Licensing note**: `SH4ZAM 0.11.0` is MIT-licensed, whereas `SH4DER-PVR` uses a custom non-MIT `LICENSE` file in its repository. Any ROC Arcade reference must treat `SH4DER-PVR` as a benchmark and architectural study rather than drop-in copyleft/permissive code.

### Console-Measured Hardware Budgets (`SH4DER-PVR`, Dec 2026)

| Operation / Path                                         | Measured Performance | Hardware / SDK Context                                                                                                                        |
| :------------------------------------------------------- | :------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------- |
| **Vertex submission (`pvr_dr`, KallistiOS default)**     | **228 ns / vertex**  | Standard KOS direct-render submission path                                                                                                    |
| **Vertex submission (`_fmovd` senders + loaded matrix)** | **159 ns / vertex**  | ~30.3% faster per-vertex submission using SH-4 64-bit `fmov.d` store-queue bursts with preloaded XMTRX                                        |
| **RAM → VRAM upload (512 KB transfer)**                  | **498 MB/s**         | Forward PVR DMA into PowerVR2 texture/framebuffer memory                                                                                      |
| **VRAM → RAM download (`sh4der_pvrx_vram_download_*`)**  | **37 MB/s**          | Background reverse PVR DMA implemented by `SH4DER-PVR` (KallistiOS lacks built-in reverse PVR DMA); SH-4 CPU continues executing concurrently |

### Engineering Takeaways for ROC Arcade

1. **Store-queue & register-resident transforms dominate fixed-function throughput**: Dropping from `228 ns/vtx` to `159 ns/vtx` saves `69 ns` per vertex—at 60 Hz (`16.67 ms` frame budget), that reclaims `~1.38 ms` per 20,000 vertices purely from submission-loop discipline.
2. **Asymmetric bus speeds dictate readback architecture**: With RAM→VRAM running at **498 MB/s** (~13.5x faster than **37 MB/s** reverse VRAM→RAM DMA), any multi-pass effect or CPU-side readback (e.g., occlusion, shadow-map inspection, or frame capture) must be asynchronous and double-buffered so the CPU is never stalled waiting on the PVR bus.

## 3. `dreamcast-rs` Archival (August 5, 2026): Out-of-Tree Compiler Fork Risk

On **August 5, 2026**, the [`dreamcast-rs`](https://github.com/dreamcast-rs) GitHub organization—which maintained `rust-for-dreamcast`, `kos-rs`, `kos-sys`, `gldc-sys`, and custom SH-4 forks of `rustc_codegen_gcc`, `gcc`, `libc`, and `rust`—was **officially archived** and is no longer maintained.

### Root Cause & Sustainability Lesson

- **No upstream LLVM SH-4 backend**: Unlike N64 (MIPS), Game Boy Advance (ARM), or modern desktop/mobile targets, SuperH SH-4 has no upstream LLVM backend. Compiling Rust for Dreamcast required keeping synchronized forks of `rustc`, `rustc_codegen_gcc`, `libgccjit`/GCC, and `libc` tracking nightly Rust churn.
- **Contrast with `kos-chain` (`GCC 15.2.0`)**: Upstream GCC still maintains the `sh-elf` backend, so `kos-chain` absorbs upstream GCC releases with minimal patchset surface, whereas `dreamcast-rs` had to rebase four tightly coupled compiler/runtime repositories continuously.
- **ROC Arcade implication**: For ROC Arcade's own host/guest ABI and fantasy-console or retro-export targets, **never couple core gameplay or platform crates to an out-of-tree compiler fork**. If a target lacks an upstream compiler backend, target a clean C ABI boundary (e.g., Roc/Rust on upstream-supported targets, or generated C/WASM/bytecode interpreted or compiled by the platform's upstream C toolchain).

## 4. `Flycast v2.7` (August 19, 2026) as Companion Verification Target

While real Dreamcast hardware remains the ground truth for SH-4 cache, store-queue, and PVR2 DMA timing, **`Flycast v2.7`** (released August 19, 2026; [flyinghead/flycast/releases](https://github.com/flyinghead/flycast/releases)) provides the primary modern Dreamcast / NAOMI / NAOMI 2 / Atomiswave / SystemSP emulator baseline:

- **DCNet**: Built-in online support across 30+ community servers.
- **Development & stress-test toggles**: 32 MB Dreamcast RAM expansion mode, SH-4 underclock/overclock controls, and NetDIMM 3.7 HLE (critical for NAOMI arcade image workflows).
- **Platform & GPU fixes**: Vulkan per-pixel sorting fixes for ARM Mali GPUs and Android Scoped Storage compliance.

## 5. Actionable Recommendations for ROC Arcade (`#28437`)

1. **Adopt an explicit "Upstream Backend Floor" rule for target support**: Before adding any retro or embedded compilation target to ROC Arcade tooling, require either an upstream LLVM/GCC backend with CI coverage or a C99/C11 FFI shim—avoiding the `dreamcast-rs` fork-maintenance trap.
2. **Instrument submission & transfer budgets in nanoseconds/MB/s**: Model ROC Arcade's frame-budget profiler after `SH4DER-PVR`'s split metrics (per-vertex submission time, forward upload bandwidth, and asynchronous readback cost) rather than aggregate FPS alone.
3. **Pair hardware-SDK notes with emulator verification matrices**: Cross-link SDK baselines (`KallistiOS 2.2.2` + `kos-chain` GCC `15.2.0`) with deterministic/regression emulators (`Flycast v2.7` for Dreamcast/NAOMI runtime features; `BizHawk` Waterbox for deterministic replay/TAS testing) so every retro platform entry documents both build and verification paths.

## Related Catalog Entries

- [Flycast v2.5 to v2.7 (2025–2026): Dreamcast/NAOMI Multiscreen, GGPO, Battle Cable, and DCNet](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)
- [BizHawk 2.10 to 2.11.1 & Dec 2026: Dreamcast Waterbox Determinism, BK2, TAStudio Greenzone, and Lua Automation](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md)
- [libdragon to Reality Development Kit (RDK): RDPQ, RSP, Opus, tiny3d, and ares Homebrew Mode](./libdragon-to-reality-development-kit-rdk-rdpq-rsp-opus-tiny3d-and-ares-homebrew-mode-for-roc-arcade-2026.md)
- [SGDK 2.11, XGM2, rescomp, and 240p Test Suite / MDFourier Calibration Contracts](./sgdk-211-xgm2-rescomp-and-240p-test-suite-mdfourier-calibration-contracts-for-roc-arcade-2026.md)
- [SNES PVSnesLib 4.8.0 & Sega Mega Drive SGDK 2.11 (2025–2026): 16-Bit PPU/VDP DMA, Lag-Frame ISR, and Asset Pipeline Lessons](./snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)
- [ares v144 to v148 (2025–2026 Refresh): SDL3 Default, CHD, C++20, parallel-RDP, and Windows ARM64 Preservation](./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)
