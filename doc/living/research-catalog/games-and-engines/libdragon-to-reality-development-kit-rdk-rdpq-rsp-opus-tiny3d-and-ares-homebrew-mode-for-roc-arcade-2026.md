# `libdragon` to Reality Development Kit (RDK): `rdpq`, RSP Opus/XM Audio, Tiny3D (`RSPL`), and Ares Homebrew-Mode Verification for ROC Arcade (2026)

- **Lane**: Research Library Lane 1 — Games & Engines (`lane1-b082`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, cartridge ABI stability contracts, strict host developer-linting modes, and Nix upstream dependency governance
- **Related catalog notes**:
  - [Ares `v144`–`v148` (2025–2026 Refresh): SDL3 Default, CHD, C++20, `paraLLEl-RDP`, and Windows ARM64 Preservation](./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)
  - [Static Binary Recompilation (`N64Recomp`, `XenonRecomp`) and Arcade AOT (2026)](./static-binary-recompilation-n64recomp-xenonrecomp-and-arcade-aot-2026.md)
  - [mGBA Save-State-in-PNG and Lua/GDB Harness for ROC Arcade Cartridge Testing (2026)](./mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026.md)
  - [Arduboy FX and Thumby Color (RP2350): Ultra-Constrained Flash Cartridge and Micro-Handheld Contracts (2026)](./arduboy-fx-and-thumby-color-rp2350-ultra-constrained-flash-cartridge-and-micro-handheld-contracts-2026.md)
  - [WASM-4 Fantasy Console: 64 KB Cartridge and Automatic Rollback Netplay (2026)](./wasm-4-fantasy-console-64kb-cartridge-and-automatic-rollback-netplay-2026.md)

## Executive Summary

**`libdragon`** — the open-source, Unlicense (public domain) Nintendo 64 homebrew SDK — underwent a decisive governance and architecture transition in late 2026. On **September 30, 2026**, original repository owner `DragonMinded` opened [`DragonMinded/libdragon#1012`](https://github.com/DragonMinded/libdragon/issues/1012) proposing an explicit anti-AI contributor policy; following community friction with active maintainers, `DragonMinded/libdragon` was **archived read-only on October 1, 2026** ([Issues](https://github.com/DragonMinded/libdragon/issues); [r/N64Homebrew summary](https://www.reddit.com/r/N64Homebrew/comments/1x2uepp/libdragon_archived/)). Active N64brew maintainers immediately moved development to the `n64brew` organization and **rehomed and renamed the SDK to Reality Development Kit (RDK)** ([`n64brew/libdragon`](https://github.com/n64brew/libdragon), updated December 2026, Unlicense).

Technically, RDK is one of the strongest real-world case studies in modernizing a constrained 1996 retro console target (93.75 MHz MIPS VR4300, 4–8 MiB RDRAM, 4 KiB RSP IMEM/DMEM, 4 KiB RDP TMEM) with modern toolchain ergonomics:

1. **Single-branch stability contract (`LIBDRAGON_PREVIEW`)**: Replaced the long-running `trunk` vs. `preview` branch split with a single unified branch where **stable** APIs carry a strict backward-compatibility promise and **preview** APIs opt in via `LIBDRAGON_PREVIEW`, promoting to stable simply by removing the macro ([`n64brew/libdragon`](https://github.com/n64brew/libdragon)).
2. **Hardware-aware high-level subsystems**: Modern **GCC 16 + Newlib** (C11), open-source **IPL3 bootcode** (up to 5x faster boot and compressed game code), **`rdpq`** (automatic 4 KiB TMEM management and `rdpq_text` TrueType Unicode layout), **32-channel RSP-accelerated audio** (WAV, VADPCM, realtime **Opus**, **XM** modules at `< 3%` CPU / `< 10%` RSP for 10 channels, **YM**), **MPEG1 RSP video** (`320x240 @ 800 Kbit/s, 20 fps`), pluggable **OpenGL 1.1 + Tiny3D** (`RSPL` custom RSP microcode), **DSO** dynamic overlay loading, and an in-tree **ASAN** memory-error detector ([libdragon.dev](https://libdragon.dev/); [Tiny3D](https://github.com/HailToDodongo/tiny3d); [PRs](https://github.com/DragonMinded/libdragon/pulls)).
3. **Accuracy-first emulator & hardware verification**: RDK explicitly recommends developing against **Ares** (with **"Homebrew mode"** enabled for ISViewer logging and hardware-compliance checks) and **Gopher64**, alongside USB-debugging flashcarts (**SummerCart64**, **64drive**, **EverDrive64**) via `UNFLoader` / `sc64deployer` ([`n64brew/libdragon`](https://github.com/n64brew/libdragon); [Hardware reference](https://github.com/stephen-moskal/n64-analogue3d-engine/blob/main/docs/HARDWARE.md)).

## Architecture & Subsystem Breakdown

| Subsystem | Verified Capability / Mechanism | Engineering Trade-Off | Source |
| --- | --- | --- | --- |
| **Toolchain & Boot** | GCC 16 + Newlib (C11), Docker build container, vanilla N64 + iQue Player target; open-source IPL3 boots up to 5x faster with compressed code | Eliminates proprietary SDK/IPL3 dependencies and speeds flashcart iteration; macOS host build scripts have occasional regressions (`#957`) | [libdragon.dev](https://libdragon.dev/), [Issues](https://github.com/DragonMinded/libdragon/issues) |
| **2D / RDP (`rdpq`)** | High/low-level RDP queue; auto-slices arbitrary sprites across 4 KiB TMEM; rotated/zoomed sprites via triangles; `mksprite` quantizer/ditherer; `rdpq_text` TrueType Unicode layout | Shields game authors from TMEM thrashing while still permitting raw color-combiner/blender control; edge cases remain in AA + cutout alpha-compare (`#949`, `#900`) | [libdragon.dev](https://libdragon.dev/), [Issues](https://github.com/DragonMinded/libdragon/issues) |
| **3D (`OpenGL 1.1` & `Tiny3D`)** | Pluggable 3D pipelines coexisting in one scene; [Tiny3D](https://github.com/HailToDodongo/tiny3d) uses scratch-written **RSPL** RSP microcode, 16 B/vertex (normals + color), BVH culling, skinned meshes (1 bone/vtx, 3 bones/tri), Fast64 glTF | Tiny3D DMAs matrices and vertices from RDRAM every draw (must stay resident in RDRAM, but enables live mutation without re-recording display lists); no abstract materials | [Tiny3D](https://github.com/HailToDodongo/tiny3d), [Small64](https://github.com/rasky/small64) |
| **Audio & FMV (RSP)** | 32-channel RSP mixer streaming from ROM: WAV, VADPCM, **Opus**, **XM** (10 ch at `< 3%` CPU & `< 10%` RSP), **YM**; **MPEG1** RSP FMV (`320x240 @ 800 Kbit/s, 20 fps`) with render-to-texture | Huge compression wins over uncompressed PCM/ADPCM; shares RSP budget with 3D microcode so audio/video/3D scheduling must be budgeted jointly | [libdragon.dev](https://libdragon.dev/) |
| **Runtime, DSO & Safety** | Preemptive RT kernel (mutexes, condvars, semaphores, C11 atomics, TLS, stack-overflow checks); **DSO** dynamic loading (e.g., video codecs, PR `#985`); **ASAN** framework (PR `#896`) | Most of libdragon/RDK is **not yet thread-safe**, limiting multithreading to constrained background tasks; ASAN trades RDRAM/cycles for early memory-bug detection | [libdragon.dev](https://libdragon.dev/), [PRs](https://github.com/DragonMinded/libdragon/pulls) |
| **Debug & Verification** | **Ares** ("Homebrew mode": ISViewer log + hardware checks), **Gopher64**, USB flashcart debug protocol (`UNFLoader`, `g64drive`, `ed64`, `sc64deployer`) | `debugf` over EverDrive X7 USB can cause severe slowdowns (`#863`); emulators focusing only on retail-game speedhacks miss homebrew hardware bugs | [`n64brew/libdragon`](https://github.com/n64brew/libdragon), [Issues](https://github.com/DragonMinded/libdragon/issues) |

## Governance History & Failure Modes

- **Single-Owner Repository Risk (Verified)**: Between 2018 and 2026, day-to-day evolution (`rdpq`, RSP audio, OpenGL 1.1, IPL3, Tiny3D ecosystem) was driven by `rasky` and N64brew contributors inside `DragonMinded/libdragon`. When `DragonMinded` returned on Sep 30, 2026 to mandate an anti-AI stance (`#1012`) and archived the repo on Oct 1, 2026, downstream CI/Docker links broke until N64brew rehomed and renamed the project to **RDK** (`n64brew/libdragon` / `n64brew/realitydevkit`). Together with the Oct 2025 `ZDoom/gzdoom` -> `UZDoom` fork, this illustrates a recurring retro-ecosystem failure mode: **personal-namespace upstream repositories with dormant owners carry abrupt archival risk even under permissive (Unlicense) or copyleft (GPLv3+) licenses**.
- **Branch Fragmentation Solved by Macro Gating (Verified)**: For years, `libdragon` users had to choose between `trunk` (missing 3D, `rdpq_text`, MPEG1, multithreading) and `preview` (breaking changes). RDK's unified branch with `LIBDRAGON_PREVIEW` eliminates merge debt between long-lived branches while giving authors an explicit compile-time contract on which APIs are frozen.
- **Hardware-vs-Emulator Divergence (Verified / Community Consensus)**: RDK warns that emulators optimized only for retail classics hide DMA alignment, RDRAM initialization, and RDP state bugs. Developing against **Ares** in Homebrew mode (with `paraLLEl-RDP`) or **Gopher64** closes ~99% of that gap before flashing to SummerCart64 / EverDrive64 (community estimate stated by RDK docs, not an independently audited benchmark).

## Cross-Platform, Wasm & Android Implications

- **Zero native Wasm/Android target in RDK**: RDK emits MIPS64 big-endian N64 ROMs (`.z64`)—running RDK cartridges on Android, desktop, or web requires either an accurate emulator (**Ares** desktop, **Gopher64** Rust desktop, or libretro `paraLLEl-N64`/`Mupen64Plus-Next` on Android) or static binary recompilation (`N64Recomp` for C/native hosts, though custom homebrew RSP microcodes like Tiny3D require host-side ucode translation or LLE RSP).
- **Build-host portability**: RDK's Dockerized GCC 16 toolchain makes Linux/Nix CI reproducible, whereas native macOS ARM64 host builds periodically hit `make`/newlib build issues (`#957`, `#850`).

## Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

1. **Adopt `STABLE` vs. `PREVIEW` Macro/Feature Gating for ROC Arcade Host ABIs**: Instead of maintaining parallel `v1` and `v2-preview` branches for `doc/roc-arcade-program/` host interfaces, expose one unified ROC Arcade host surface where experimental capabilities (3D pipelines, shader hooks, streaming audio codecs) require an explicit cartridge manifest opt-in (`preview_apis: [...]`) and graduate cleanly without breaking shipped cartridges.
2. **Build an Ares-Style `--homebrew-strict` Verification Mode into the ROC Arcade Host**: Add an opt-in developer lint mode to the ROC Arcade runner that enforces strict memory/buffer bounds, deterministic clock/RNG checks, structured debug-log capture (analogous to ISViewer / `debug_init_usblog()`), and frame-budget warnings—so cartridges tested on desktop don't silently fail on Android or Wasm hosts.
3. **Borrow RDK's Compressed-Asset + Streaming Audio Discipline**: RDK's automatic asset compression (`mksprite` + IPL3 compressed payloads) and ROM-streaming Opus/XM audio demonstrate how sub-megabyte cartridges can deliver rich audio/fonts without bloating RAM—directly transferable to ROC Arcade's cartridge bundle format and Wasm PWA cold-start budgets.
4. **Pin Community-Org Upstreams in Nix Flakes**: Both `GZDoom -> UZDoom` and `libdragon -> RDK` confirm that `developing-today/code` Nix flakes and research references should pin exact commit hashes and prefer multi-maintainer community orgs (`n64brew`, `UZDoom`) over single-owner personal repos.

## Verification & Source Classification

- **Verified facts**: `DragonMinded/libdragon` archived Oct 1, 2026 (`#1012` opened Sep 30, 2026); rehomed/renamed to Reality Development Kit (RDK) at `n64brew/libdragon` (Unlicense); GCC 16 + Newlib, `LIBDRAGON_PREVIEW` stability policy, `rdpq`/`rdpq_text`, 32-channel RSP mixer (WAV/VADPCM/Opus/XM/YM), MPEG1 RSP player, open-source IPL3, Tiny3D `RSPL` microcode & 16 B/vertex layout, Ares Homebrew mode & Gopher64 recommendation, and PRs `#896` (ASAN), `#985` (DSO video codecs), `#1009` (4-chip RDRAM init).
- **Project/community claims**: "Develop 99% of your game using RDK and Ares", "up to 5x faster" IPL3 boot, `< 3%` CPU / `< 10%` RSP for 10-channel XM, and `320x240 @ 800 Kbit/s, 20 fps` MPEG1 performance are RDK documentation figures not independently benchmarked in this sandbox.
- **Speculation / synthesis**: Applying `LIBDRAGON_PREVIEW` gating and Ares-style strict verification mode to ROC Arcade's host contract.

## Primary Sources

- [n64brew/libdragon — Reality Development Kit (RDK)](https://github.com/n64brew/libdragon)
- [libdragon.dev — Feature & Architecture Overview](https://libdragon.dev/)
- [DragonMinded/libdragon Issues (Archived Oct 1, 2026)](https://github.com/DragonMinded/libdragon/issues)
- [DragonMinded/libdragon#1012 — Explicit Anti-AI Contributor Stance](https://github.com/DragonMinded/libdragon/issues/1012)
- [DragonMinded/libdragon Pull Requests (ASAN `#896`, DSO `#985`, Branch Unity `#1006`, RDRAM `#1009`)](https://github.com/DragonMinded/libdragon/pulls)
- [HailToDodongo/tiny3d — Custom RSPL 3D Microcode & Library for RDK](https://github.com/HailToDodongo/tiny3d)
- [rasky/small64 — N64 4K Intro Architecture & RSPL Notes](https://github.com/rasky/small64)
- [r/N64Homebrew — Libdragon Archived & N64brew Fork Thread (Oct 2026)](https://www.reddit.com/r/N64Homebrew/comments/1x2uepp/libdragon_archived/)
- [stephen-moskal/n64-analogue3d-engine HARDWARE.md — Ares v148 Homebrew Mode & `sc64deployer`](https://github.com/stephen-moskal/n64-analogue3d-engine/blob/main/docs/HARDWARE.md)
