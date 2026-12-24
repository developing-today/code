# shadPS4 (`v0.8`–`v0.21.0` & Dec 2026 Nightlies): C++ PS4 Direct x86-64 Execution, GCN/Vulkan Recompiler, `sceNet` P2P & Rosetta 2

- **Slug**: `shadps4-v08-to-v021-2025-2026`
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `lane1-b047` (`research-library-lane1-b047-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [shadPS4 Core/Launcher Split, `.zar` Archives & Shader Recompiler Lessons for ROC Arcade](./shadps4-core-launcher-split-zar-archives-and-shader-recompiler-lessons-for-roc-arcade-2026.md)
  - [RPCS3 (2025–2026): 80% PS3 Playable & Namco System 357/369](./rpcs3-2025-2026-80pct-playable-namco-system-357-369-arcade-rsx-rearchitecture-and-arm64-atomics-2026.md)
  - [RPCS3 ARM64 LL/SC Contention & RSX Surface-Cache Lessons](./rpcs3-arm64-llsc-contention-and-rsx-surface-cache-lessons-for-roc-arcade-hosts-2026.md)

## 1. Executive Summary & 2025–2026 Velocity

**shadPS4** is an open-source C++ PlayStation 4 emulator targeting Windows, Linux, macOS, and FreeBSD ([`shadps4-emu/shadPS4`](https://github.com/shadps4-emu/shadps4)). What began as an early-stage project capable of booting 2D titles accelerated dramatically across 2025–2026, shipping rapid milestone releases — `v0.18.0` (_UltraPersona_, Aug 18, 2026), `v0.19.0` (_The Shadoween special_, Oct 2, 2026), `v0.20.0` (_Dead Or Stephen 5 - The Comeback_, Oct 14, 2026), **`v0.21.0` (_Until Mavethee Dawn_, Oct 30, 2026)**, and active December 2026 pre-releases (`Pre-release-shadPS4-2026-12-17-620a7e1`) ([`shadPS4` Releases](https://github.com/shadps4-emu/shadPS4/releases), [Bezel Tracker](https://retrobezel.com/retro-news/emulators/shadps4/)).

Verified playable/bootable flagship titles cited directly by upstream include _Bloodborne_, _Dark Souls Remastered_, and _Red Dead Redemption_ (using legally dumped PS4 system modules), while Linux retrogaming distributions such as Batocera have already switched from forks like ShadPS4 Plus to upstream shadPS4 with `.zar` archive support ([Batocera Changelog](https://batocera.org/changelog)).

## 2. Core Architecture & 2026 Engineering Advances

### 2.1 Direct x86-64 Execution, CPU Patching & Rosetta 2 Workarounds

Because the PlayStation 4 uses an AMD Jaguar x86-64 APU, shadPS4 executes guest x86-64 code directly (Wine/compatibility-layer style) with targeted binary patching (`cpu_patches`) and HLE/LLE OrbisOS syscall & library shims rather than full instruction-set interpretation:

- **Memory & Address Space**: Guest modules are loaded below 4 GiB, with reserved-region coalescing in POSIX address spaces, lock-free `region_manager` bypass checks when no state update is needed, and `page_manager` fault probing constrained within faulting pages ([`shadPS4` Releases](https://github.com/shadps4-emu/shadPS4/releases)).
- **Apple Silicon / Rosetta 2**: Intel Macs are explicitly unsupported and macOS builds require **macOS 26.0+** ([`shadps4-emu/shadPS4`](https://github.com/shadps4-emu/shadps4)). Dec 2026 nightlies added targeted `cpu_patches` working around a Rosetta 2 crash on `VMASKMOVPS`/`PD` and fixing register clobbering in that workaround.

### 2.2 GCN / Liverpool PM4 & Vulkan Shader Recompiler

Translating the PS4's AMD GCN (Liverpool) GPU command streams and low-level `libSceGnm` calls onto host Vulkan is shadPS4's primary engineering challenge:

- **PM4 & GNM Driver**: Implements `CE`/`DE` counter synchronization in PM4 packets, `sceGnmSetGsRingSizes`, `sceGnmSetupMipStatsReport`, `sceGnmRequestFlipAndSubmitDone`, `sceGnmDrawIndirectCountMulti`, and `sceGnmComputeWaitSemaphore`.
- **Texture Cache & Video Core**: Stencil-only depth targets with decoupled stencil sizing, `FMask` formats, `STENCILOPVAL` for GCN `ReplaceOp` stencil writes, zero/one `MIN`/`MAX` blend factors, and shader lowering of `ballot` + `MBCNT` as a pair.
- **Diagnostics**: Frame info overlay now exposes per-frame draw call and compute dispatch counts, plus RenderDoc integration on macOS.

### 2.3 OrbisOS Libraries, `sceNet` P2P & Core/GUI Split

- **Core vs. `QtLauncher` Split**: Upstream explicitly decoupled the `shadPS4` emulator core from the graphical frontend (`QtLauncher`), while also shipping a clean-process **Big Picture Mode** supporting recursive folder scanning, `.zar` compressed game archives, `play_time.txt` tracking, and `shadnet` notifications ([`shadps4-emu/shadPS4`](https://github.com/shadps4-emu/shadps4), [`shadPS4` Releases](https://github.com/shadps4-emu/shadPS4/releases)).
- **Networking & Input**: `sceNet` was rewritten with **P2P support** (plus HTTP credential redaction in logs), and a notable input bug that accidentally applied **33 ms of analog smoothing** to controller sticks and triggers was fixed.
- **System Modules**: Still requires legally dumped PS4 LLE system modules (and supports RIF entitlements and `sceLibcInternalMemoryMutexEnable` LLE at startup).

## 3. Failure Modes & Current Limitations

1. **Early-Stage Stability**: Upstream explicitly warns not to expect a flawless experience; sparse backing offsets, memory budgeting, texture-cache depth/color aliasing, and unimplemented `sysmodule` exports remain active crash/corruption vectors.
2. **Platform & OS Floor**: macOS requires macOS 26.0+ on Apple Silicon (no Intel Mac support); no Android or Wasm target exists due to x86-64 direct execution and high-tier Vulkan requirements.
3. **Host Timer & Precision Sensitivity**: Accurate frame pacing required refactoring `AccurateSleep` to reuse one high-resolution waitable timer per thread.

## 4. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

- **Headless Core + Separate Launcher Architecture**: shadPS4's clean separation of the CLI/core binary (with `--mount` and clean-process launch) from `QtLauncher` mirrors the ideal split between a headless ROC Arcade runtime and `id`/`launchpad` UI shells.
- **Zero-Latency Input Discipline**: The accidental 33 ms analog smoothing bug is a sharp reminder to audit every input path in ROC Arcade hosts for unintended smoothing/filtering latency.
- **Compressed Read-Only Cartridge Archives (`.zar`)**: Supporting mounted compressed archives directly in the runtime avoids unpacking gigabytes of assets on disk.

## 5. Primary Citations

- [`shadps4-emu/shadPS4` GitHub Repository](https://github.com/shadps4-emu/shadps4)
- [`shadps4-emu/shadPS4` Releases (`v0.16.0`–`v0.21.0` & Dec 17, 2026 Pre-Release)](https://github.com/shadps4-emu/shadPS4/releases)
- [Bezel — shadPS4 Release Tracker (`v0.21.0` & Dec 2026 builds)](https://retrobezel.com/retro-news/emulators/shadps4/)
- [Batocera Changelog — shadPS4 `.zar` & Upstream Integration](https://batocera.org/changelog)
