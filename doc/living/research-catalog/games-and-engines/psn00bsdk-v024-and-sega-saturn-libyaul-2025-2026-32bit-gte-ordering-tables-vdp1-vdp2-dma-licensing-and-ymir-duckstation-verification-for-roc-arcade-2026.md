# PlayStation 1 `PSn00bSDK` (`v0.24`) & Sega Saturn `libyaul` (2025–2026): 32-Bit GTE Ordering Tables, Dual-SH-2 VDP1/VDP2 DMA, Licensing Clean-Room Boundaries, and `DuckStation`/`Ymir v0.4.3` Verification for ROC Arcade

- **Catalog Lane**: Research Library Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Program Alignment**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`), `doc/roc-arcade-program/`
- **Audit Date**: 2026-12-28
- **Status**: Active reference (fifth-generation 32-bit homebrew SDKs & emulator-in-the-loop verification)

## Executive Summary

Fifth-generation 32-bit console homebrew sits at the inflection point between fixed-function 2D tilemaps and programmable 3D command pipelines. In 2025–2026, the two most instructive open-source SDKs for this generation—**`PSn00bSDK` (`v0.24`)** for PlayStation 1 (and preliminary Konami System 573 arcade hardware) and **`libyaul`** (alongside bare-metal `libsaturn`) for Sega Saturn—expose contrasting hardware programming models that map directly onto ROC Arcade runtime architecture, deterministic rendering verification, and clean-room IP hygiene.

- **PS1 (`PSn00bSDK v0.24`)**: Single-CPU MIPS R3000A + coprocessor Geometry Transformation Engine (GTE) feeding a 1024×512 16-bit VRAM framebuffer through DMA-linked reverse Ordering Tables (`ClearOTagR()` terminated by `0x00FFFFFF`). Release `v0.24` introduces tagless display-list primitives (`POLY_FT4_T`, `SPRT_T`) for multi-primitive DMA packet packing, GPU IRQ display-list submission (`DrawOTagIRQ()`, `DrawOTagEnvIRQ()`), DMA priority control (`SetDMAPriority()`/`GetDMAPriority()`), `PCDRV` host I/O (`psxsn.h`), MDEC bitstream v3 lookup-table sizing (`DecDCTvlcCopyTableV3`), freestanding C++ STL support (`--disable-hosted-libstdcxx`), `mkpsxiso 2.03`, and an `elf2x` region-string fix specifically for **DuckStation** region autodetection.
- **Sega Saturn (`libyaul`, MIT)**: Dual-SH-2 (`sh2eb-elf`, GCC 14) asymmetric/cooperative execution targeting split **VDP1** (quad/sprite command lists) and **VDP2** (scrolling & rotational background planes), SMPC input/system control, SCSP audio, CD Block, and CPU/SCU DMA. Active 2025–2026 community ports and tooling demonstrate **deterministic VDP1 command-list hashing** producing identical hashes on real Saturn consoles and emulators, paired with **`Ymir` (`v0.2.0` → `v0.4.3`, Dec 2026)** bringing low-level CD Block emulation, a Vulkan backend, 60 fps 1-minute rewind + forward/backward frame stepping, VRR low-latency fullscreen, and a WIP debugger across Windows, macOS, Linux, and FreeBSD (`x86_64`/`ARM64`).
- **Licensing & Clean-Room Boundary (Critical Finding)**: While `PSn00bSDK`'s core libraries and CMake scripts are **MPL-2.0** (with `mkpsxiso`/`dumpsxiso` under GPLv2+ and the bundled GCC toolchain under GPLv3), upstream's own README To-Do flags that portions of `libpsxgte` assembly were lifted from Sony libraries and remain in a legal gray area until rewritten clean-room. By contrast, `libyaul` is MIT-licensed and `celsowm/libsaturn` provides a zero-SGL bare-metal alternative. Any ROC Arcade toolchain or clean-room runtime adopting 32-bit patterns must isolate SDK headers/assembly behind a strict provenance gate.

## Comparative Architecture: PS1 (`PSn00bSDK v0.24`) vs. Sega Saturn (`libyaul`)

| Dimension | PlayStation 1 (`PSn00bSDK v0.24`) | Sega Saturn (`libyaul` / `libsaturn`) | ROC Arcade Architectural Takeaway |
| :--- | :--- | :--- | :--- |
| **CPU & Toolchain** | Single MIPS R3000A + GTE coprocessor; GCC C/C++ with freestanding STL (`--disable-hosted-libstdcxx`) | Dual Hitachi SH-2 (`sh2eb-elf`, GCC 14) master/slave execution | Single-thread deterministic command building vs. explicit dual-worker work queues without cache-coherency assumptions |
| **Display Pipeline** | 1024×512 16-bit VRAM; reverse Ordering Tables (`ClearOTagR()`, `0x00FFFFFF` terminator); tagless primitives (`POLY_FT4_T`, `SPRT_T`) | Split **VDP1** (distorted-quad/sprite command table) + **VDP2** (normal & rotational tile/bitmap layers) | Separate immutable command-list encoding from backend submission; batch draw calls into contiguous packet buffers |
| **DMA & Interrupts** | GPU IRQ display-list submission (`DrawOTagIRQ()`, `DrawOTagEnvIRQ()`); `SetDMAPriority()`/`GetDMAPriority()` | CPU DMA + SCU DMA channels; explicit VBlank/HBlank sync across VDP1/VDP2 | Expose frame-budgeted async transfer queues and explicit priority lanes rather than ad-hoc blocking copies |
| **Media & Host I/O** | Hardware MDEC (`psxpress`, `DecDCTvlcCopyTableV3`), `mkpsxiso 2.03`, `PCDRV` (`psxsn.h`), experimental `dlfcn.h` | Low-level CD Block streaming, SMPC, SCSP sound CPU, backup RAM | Pair packaged disc/cartridge image builders with host-FS dev hooks (`PCDRV`-style) for sub-second edit-run loops |
| **Arcade Hardware Overlap** | Preliminary **Konami System 573** arcade board support | Sega ST-V (Titan) shares Saturn VDP1/VDP2/dual-SH-2 lineage | Console-to-arcade hardware parity validates keeping ROC Arcade platform HALs thin over shared silicon models |
| **License & IP Hygiene** | Core **MPL-2.0**; `mkpsxiso` GPLv2+; GCC GPLv3; **`libpsxgte` clean-room rewrite still pending** | **`libyaul` MIT**; `celsowm/libsaturn` bare-metal (no SGL/libyaul dependency) | Enforce automated SPDX + clean-room provenance checks before vendoring any retro SDK or assembly math kernel |
| **Primary 2026 Verification Emulator** | **DuckStation** (region autodetection fixed via `elf2x` in `v0.24`, PGXP, runahead) | **Ymir `v0.4.3`** (low-level CD Block, Vulkan backend, 60 fps rewind, frame stepping, WIP debugger) | Combine deterministic command-list hash checks with frame-stepping emulators in CI |

## PlayStation 1 & Konami System 573: `PSn00bSDK v0.24` Deep Dive

The [Lameguy64/PSn00bSDK](https://github.com/lameguy64/psn00bsdk) project (1.2k GitHub stars) is the de facto modern open-source C/C++ SDK for PlayStation 1 homebrew. Rather than wrapping Sony's proprietary PsyQ binaries, it provides open libraries covering GPU packet generation (`psxgpu`), GTE fixed-point math (`psxgte`), MDEC hardware video/image decompression (`psxpress`), CD-ROM/ISO packaging (`mkpsxiso`), and experimental runtime dynamic linking (`dlfcn.h`).

### Key Technical Additions in `v0.24`

Per the [PSn00bSDK Releases](https://github.com/Lameguy64/PSn00bSDK/releases) changelog, `v0.24` targets real-world frame-budget bottlenecks and emulator workflow friction:

1. **Tagless Display-List Primitives (`POLY_FT4_T`, `SPRT_T`)**: Standard PS1 Ordering Table entries prepend a 32-bit linked-list tag to every primitive, wasting RAM bandwidth and DMA burst efficiency when submitting homogeneous quads or sprites. Tagless variants allow packing multiple consecutive primitives under a single DMA packet header, reducing bus overhead while keeping reverse-painter's-algorithm Z-sorting (`ClearOTagR()`, terminated by `0x00FFFFFF`).
2. **GPU IRQ-Driven Submission & DMA Arbitration**: `DrawOTagIRQ()` and `DrawOTagEnvIRQ()` let games drive Ordering Table dispatch via GPU interrupts instead of busy-waiting, while `SetDMAPriority()` and `GetDMAPriority()` expose explicit bus arbitration between GPU, MDEC, SPU, and CD-ROM DMA transfers.
3. **MDEC Bitstream v3 & Scratchpad Sizing**: `DecDCTvlcCopyTableV3` enables explicit scratchpad lookup-table placement for hardware MDEC decoding, avoiding main-RAM stalls during full-motion video or compressed texture streaming.
4. **Developer Ergonomics & DuckStation Interop**: `v0.24` adds `PCDRV` host file I/O (`psxsn.h`) for iterating on assets without rebuilding full disc images, bundles `mkpsxiso 2.03`, enables a freestanding C++ STL subset (`--disable-hosted-libstdcxx`), and fixes `elf2x` region-string generation so **DuckStation** accurately autodetects executable region without manual overrides.
5. **Arcade Hardware Bridge (Konami System 573)**: Preliminary System 573 support demonstrates how closely fifth-generation arcade boards track consumer console SDKs when memory maps, BIOS hooks, and storage buses are abstracted cleanly.

### Licensing & Clean-Room Provenance Caveat

Inspecting [PSn00bSDK LICENSE.md](https://github.com/Lameguy64/PSn00bSDK/blob/master/LICENSE.md) and the upstream README To-Do reveals a critical distinction for ROC Arcade governance:

- **Mixed Component Licensing**: Core SDK libraries and CMake build scripts are **MPL-2.0**; `mkpsxiso` and `dumpsxiso` are **GPLv2+**; the bundled GCC cross-toolchain is **GPLv3**; helper dependencies include `tinyxml2` (zlib), `miniaudio` (public domain), and `libflac` (Xiph).
- **Pending `libpsxgte` Clean-Room Rewrite**: Upstream explicitly warns in its README To-Do that portions of `libpsxgte` assembly were lifted from original Sony libraries and remain in a legal gray area until rewritten from scratch. ROC Arcade projects must **never** copy or vendor `libpsxgte` assembly; any fixed-point matrix/GTE-inspired math kernels in Roc/Rust/Zig must be authored strictly from public architectural specifications.

## Sega Saturn: `libyaul`, Bare-Metal `libsaturn`, and Deterministic VDP1 Hashing

Sega Saturn homebrew presents a fundamentally different concurrency and rendering discipline than PS1: two 28.6 MHz SH-2 CPUs share bus access without hardware cache snooping, while rendering splits across **VDP1** (quad/sprite command tables rasterized into a double-buffered framebuffer) and **VDP2** (scrolling tilemaps, bitmap layers, and hardware rotational planes).

### Ecosystem Status in 2025–2026

- **`libyaul` (MIT License)**: Remains the primary open-source Saturn SDK targeting `sh2eb-elf` (GCC 14), providing structured drivers for VDP1 command lists, VDP2 layers, SMPC, SCSP, CD Block, and CPU/SCU DMA. Active 2025–2026 community projects continue to validate it for demanding 3D and arcade ports, including the December 2, 2026 Sega Saturn port of *Twisted Metal 2* v1.1 ([RetroGameTalk](https://retrogametalk.com/threads/twisted-metal-2-ported-to-sega-saturn.78787/)), ongoing 2025 homebrew updates covered by [Sega Saturn Shiro](https://www.segasaturnshiro.com/2025/05/10/impressive-wip-homebrew-gets-first-update-since-2021/), and arcade-to-Saturn port work such as [captain-commando-saturn](https://github.com/wesker-the-ai/captain-commando-saturn).
- **Zero-Dependency Bare-Metal Alternative**: [`celsowm/libsaturn`](https://github.com/celsowm/libsaturn) demonstrates a minimal bare-metal Saturn library free of both Sega's legacy SGL and `libyaul`, useful as a reference when auditing minimal register-level startup and DMA paths.
- **Deterministic VDP1 Command-List Hashing**: In December 2026, community Saturn development-environment work ([r/decomps](https://www.reddit.com/r/decomps/comments/1y9o0ae/janus_a_full_sega_saturn_development_environment/)) demonstrated 32-step dual-SH-2 3D test suites whose **VDP1 command lists produce bit-identical hashes across real Sega Saturn hardware and emulators**. This is a high-leverage verification pattern for ROC Arcade: hashing the serialized render command buffer (rather than only post-rasterization screenshots) isolates game-logic and geometry determinism from GPU driver or shader variance.

## Emulator-in-the-Loop Verification: `DuckStation` & `Ymir` (`v0.2.0` → `v0.4.3`)

Modern 32-bit homebrew workflows pair SDK builds directly with high-accuracy emulators that expose debugging and determinism primitives:

- **Sega Saturn — `Ymir` (`v0.2.0` → `v0.4.3`, Dec 15–16, 2026)**: Built in C++20 with SDL3 ([ymir-emu/Ymir](https://github.com/ymir-emu/Ymir), [FreshPorts](https://www.freshports.org/emulators/Ymir), [Emu-Land](https://www.emu-land.net/en/news/last), [InsertMoreCoins](https://www.insertmorecoins.es/en/ymir-sega-saturn-emulator-2026/)), `Ymir` rapidly matured across 2025–2026:
  - `v0.2.0` added **low-level CD Block emulation**, closing a major accuracy gap for streaming-heavy Saturn titles and homebrew.
  - `v0.4.3` (Dec 2026) added a **Vulkan graphics backend** alongside existing hardware/software paths, **60 fps 1-minute rewind** with **forward and backward single-frame stepping**, VRR low-input-lag fullscreen, an integrated backup memory manager, and a WIP debugger across Windows, macOS, Linux, and FreeBSD (`x86_64` and `ARM64`).
- **PlayStation 1 — `DuckStation`**: Pairs with `PSn00bSDK v0.24`'s `elf2x` region-string fix for zero-friction executable boot, runahead latency reduction, and PGXP geometry precision testing (noting DuckStation's PolyForm/CC licensing boundaries documented in our sibling entry).

## Actionable Lessons for ROC Arcade (`#28437`) & `doc/roc-arcade-program/`

1. **Adopt Command-List Hash Golden Tests (Saturn VDP1 Pattern)**: Before relying solely on pixel-diff screenshots in ROC Arcade CI, hash the deterministic per-frame draw-command stream produced by Roc game logic. Like the Dec 2026 Saturn VDP1 32-step tests, command-list hashes catch logic/physics/culling drift identically across CPU architectures and rendering backends without GPU driver noise.
2. **Batch Homogeneous Draw Primitives into Tagless Packets (`PSn00bSDK v0.24` Pattern)**: ROC Arcade host platforms (Roc → Rust/Zig ABI) should support contiguous, header-amortized primitive slices for sprites and textured quads rather than per-entity FFI or tagged-node overhead, mirroring `POLY_FT4_T`/`SPRT_T`.
3. **Separate Host-FS Dev Loops from Immutable Bundle Packaging**: Pairing `PCDRV`-style host file loading during development with deterministic archive/ISO builders (`mkpsxiso`-style) keeps iteration loops sub-second while guaranteeing reproducible release bundles.
4. **Enforce Clean-Room Provenance Gates**: Track SPDX licenses and upstream clean-room caveats (such as `PSn00bSDK`'s `libpsxgte` assembly warning) in `doc/roc-arcade-program/` before referencing or porting any fifth-generation math or hardware abstraction code.
5. **Leverage Frame-Stepping & Rewind Emulators for Reference Studies**: Use `Ymir v0.4.3`'s forward/backward frame stepping and rewind alongside `DuckStation` when studying fifth-generation arcade/console game feel, input latency, and VBlank pacing for ROC Arcade catalog entries.

## Related Research Catalog Entries

- [Ymir v0.3 to v0.4.3 (2025–2026): Sega Saturn Emulator, D3D12 HW VDP, Vulkan, Threaded SCSP & 96% Compatibility for ROC Arcade](./ymir-v03-to-v043-2025-2026-sega-saturn-emulator-d3d12-hw-vdp-vulkan-threaded-scsp-96pct-compatibility-and-roc-arcade-2026.md)
- [DuckStation (2024–2026): PSX PGXP, Multi-Arch JIT, Runahead & PolyForm/CC Licensing (QuackStation Fork)](./duckstation-2024-2026-psx-pgxp-multiarch-jit-runahead-and-polyform-cc-licensing-quackstation-fork-2026.md)
- [PSXRecomp & Wasm-First Static Recompilation (`repsiman` & `PS2Recomp`)](./psxrecomp-and-wasm-first-static-recompilation-repsiman-and-ps2recomp-2026.md)
- [libdragon to Reality Development Kit (RDK): RDPQ, RSP Opus, Tiny3D & Ares Homebrew Mode for ROC Arcade](./libdragon-to-reality-development-kit-rdk-rdpq-rsp-opus-tiny3d-and-ares-homebrew-mode-for-roc-arcade-2026.md)
- [SNES PVSnesLib 4.8.0 & Sega Mega Drive SGDK 2.11 (2025–2026): 16-Bit PPU/VDP DMA, Lag-Frame ISR & Asset Pipeline Lessons for ROC Arcade](./snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)
- [Flycast v2.5 to v2.7 (2025–2026): Dreamcast/NAOMI Multi-Screen, GGPO, Battle Cable & DCNet](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)
