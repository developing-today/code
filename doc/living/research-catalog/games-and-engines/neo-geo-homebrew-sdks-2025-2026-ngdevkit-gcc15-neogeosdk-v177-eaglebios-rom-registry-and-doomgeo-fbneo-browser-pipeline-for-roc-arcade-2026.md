# Neo Geo Homebrew SDKs & Release Engineering (2025–2026): `ngdevkit` (GCC 15.3 / SDCC 4.4 / `nullbios`), `NeoGeoSDK v1.7.7` (`EagleBIOS`, `make api-check`, Immutable ROM Registry), and `DoomGeo` EmulatorJS/FBNeo Browser Pipeline for ROC Arcade

- **Catalog Lane**: Research Library Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Program Alignment**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`), `doc/roc-arcade-program/`
- **Audit Date**: 2026-12-28
- **Status**: Active reference (SNK Neo Geo MVS/AES/CD open toolchains & clean-room release pipelines)

## Executive Summary

While our sibling hardware entries document the SNK Neo Geo MVS/AES silicon (68000 + Z80 + YM2610, sprite-only LSPC2 pipeline, and FIX layer), 2025–2026 brought a major leap in **open-source Neo Geo SDKs, clean-room replacement BIOS firmware, and automated CI/browser release engineering** that map directly onto ROC Arcade Catalog (`#28437`) governance:

1. **`dciabrin/ngdevkit` (LGPL-3.0 / GPL-3.0)**: The established low-level C/C++ Neo Geo SDK, updated with a modern **GCC 15.3 + newlib 4.0** `m68k` cross-toolchain, **SDCC 4.4** for Z80/YM2610 audio drivers, `vromtool` Furnace tracker (`.fur`) integration, clean-room **`nullbios`** replacement firmware, remote **GDB** source-level debugging (`emudbg` over port `2159`), and a modified `GnGeo` emulator with libretro GLSL CRT shaders alongside MAME test targets.
2. **`eaglesoftware777/neogeosdk` (`v1.2.0` May 2026 → `v1.7.7` Nov 2026, MIT License)**: A newer batteries-included C / C++14 Neo Geo MVS, AES, and experimental Neo Geo CD SDK introducing a **frozen additive Framework 1.0 C ABI** enforced by `make api-check`, VBlank-deferred VRAM/sound queues (`NG_VRAM_DEFER`, `NG_SOUND_QUEUE`), dirty-cell FIX layer updates, clean-room **`EagleBIOS` / `EagleBIOS-CD`**, and an **immutable byte-hash ROM registry (`releases/rom-registry.json`)** with automated MAME QA launchers (`tools/mame_bats.py`) and frame/VRAM counters (`make PERF=1` / `PERF=2`).
3. **`sabino/DoomGeo` (June 2026)**: Demonstrates offline WAD compilation into Neo Geo sprite-control-block updates (no software framebuffer) paired with **zero-install browser playback via EmulatorJS/FBNeo** using a Freedoom ROM packaged into an FBNeo-compatible romset (`magdrop2` wrapper).

## Comparative Matrix: `ngdevkit` vs. `NeoGeoSDK v1.7.7` vs. ROC Arcade Catalog Takeaways

| Dimension                       | `dciabrin/ngdevkit`                                                                       | `eaglesoftware777/neogeosdk` (`v1.7.7`)                                                                                                        | ROC Arcade (`#28437`) Takeaway                                                                                 |
| :------------------------------ | :---------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- |
| **License**                     | **LGPL-3.0** (libs/headers/`emudbg`) + **GPL-3.0** (toolchain/examples)                   | **MIT License** (SDK & 2D/genre engines; note separate CC/Apache voice asset attributions)                                                     | Track SDK vs. asset license boundaries explicitly in catalog manifests                                         |
| **Toolchain & Languages**       | `m68k` **GCC 15.3** + `newlib 4.0` (C/C++); Z80 **SDCC 4.4** (C/ASM); `vromtool` (`.fur`) | `x-tools v3` GCC `m68k-unknown-elf` (plain C & C++14); Python 3 Artbox PNG→sprite/FIX + custom YM2610 ASM/C driver                             | Pair a thin C/Roc ABI with deterministic asset-baking scripts (`PNG`/audio → binary packs)                     |
| **Clean-Room Firmware**         | **`nullbios`** (open replacement BIOS for MAME/GnGeo/RetroArch)                           | **`EagleBIOS`** (`sp-s2.sp1`, `neo-epo.bin`, `sm1.sm1`, `sfix.sfix`, `000-lo.lo`) + experimental `EagleBIOS-CD`                                | Never require proprietary system ROMs in CI; ship clean-room stub/boot firmware                                |
| **API Stability & QA**          | Direct hardware headers matching NeoGeo Dev Wiki; `emudbg` remote GDB (`:2159`)           | Frozen **Framework 1.0** (`docs/api/framework_v1.txt`, `make api-check`), `rom-registry.json`, `audit_release.py`, `mame_bats.py`              | Adopt `make api-check` + immutable byte-hash registries (`changed bytes = new version`) for ROC Arcade bundles |
| **Performance Primitives**      | Direct LSPC2/VRAM register control                                                        | `NG_VRAM_DEFER`, `NG_SOUND_QUEUE`, dirty-cell FIX writes, `ng_fix_blank_rows()`, divide-free palette mixing, `playSFXWide()` (ADPCM-A 256–511) | Defer render/audio mutations to frame boundaries and avoid expensive CPU divides on hot loops                  |
| **Verification & Web Delivery** | `make gngeo` / `make mame` / `make mame-mvs` + GDB                                        | `tools/release_all_games.sh` + MAME per-stage launchers + `PERF=1`/`PERF=2` (real MVS/AES/NeoSD hardware tests WIP)                            | Combine headless emulator smoke runs with browser-playable Wasm/EmulatorJS previews (`DoomGeo` pattern)        |

## Deep Dive 1: `dciabrin/ngdevkit` (GCC 15.3, SDCC 4.4, `nullbios` & Remote GDB)

Maintained by Damien Ciabrini ([dciabrin/ngdevkit](https://github.com/dciabrin/ngdevkit), [ngdevkit-examples](https://github.com/dciabrin/ngdevkit-examples), [ngdevkit-toolchain](https://github.com/dciabrin/ngdevkit-toolchain)), `ngdevkit` is the long-standing low-level open-source C/C++ development kit for SNK Neo Geo MVS and AES:

- **Modernized Dual-CPU Cross-Toolchain**: Targets the primary Motorola 68000 with **GCC 15.3 + newlib 4.0** and the secondary Z80 sound CPU (driving the Yamaha YM2610 FM/SSG/ADPCM synthesizer) with **SDCC 4.4**. Late-2026 commits in `ngdevkit-examples` also maintain `vromtool` rules stripping Furnace tracker (`.fur`) inputs for modern chiptune workflows.
- **Clean-Room `nullbios` & Emulator-Agnostic Debugging (`emudbg`)**: Ships an open-source replacement BIOS (`nullbios`, also reused in community retro-box projects) so developers can legally boot and test ROMs in MAME or GnGeo without dumping SNK system ROMs. Its companion [`dciabrin/emudbg`](https://github.com/dciabrin/emudbg) (LGPL-3.0) exposes source-level remote GDB debugging (`target remote :2159`, `b main.c:52`) inside a patched `GnGeo` supporting libretro GLSL CRT scanline shaders (`qcrt-glsl`), while `make mame` / `make mame-mvs` provides higher-accuracy audio verification.
- **Windows Toolchain Note**: Upstream deprecated `mingw64` in favor of the `UCRT64` MSYS2 subsystem (`MSYSTEM=UCRT64`).

## Deep Dive 2: `eaglesoftware777/neogeosdk` (`v1.2.0` → `v1.7.7`, 2026)

Released across May–November 2026 under the **MIT License** ([eaglesoftware777/neogeosdk](https://github.com/eaglesoftware777/neogeosdk), [v1.7.7 Announcement](https://github.com/eaglesoftware777/neogeosdk/blob/main/docs/releases/ANNOUNCEMENT_v1.7.7.md), [r/neogeo v1.2.0](https://www.reddit.com/r/neogeo/comments/1t6pto3/neo_geo_sdk_v120/)), `NeoGeoSDK` packages a full reusable 2D engine (plain C and C++14), four genre engines (including `ng_fight` with shared cancel routes, landing squat, and table-driven motion inputs), seven playable games, and production-grade release engineering:

1. **Frozen Additive Framework 1.0 Contract (`make api-check`)**: Starting in `v1.7.1`, every public C symbol is recorded in `docs/api/framework_v1.txt` and verified automatically by `make api-check` inside `make test`, guaranteeing strictly additive evolution (`NG_SDK_VERSION`, `NG_FRAMEWORK_VERSION`) so `v1.7.0` games compile unchanged on `v1.7.7`.
2. **Frame-Budgeted VBlank & Audio Architecture**:
   - `NG_VRAM_DEFER` batches sprite-group and FIX-layer writes into VBlank, while `NG_SOUND_QUEUE` decouples 68000→Z80 sound commands from frame stalls.
   - Dirty-cell FIX rendering + `ng_fix_blank_rows()` cut tilemap update overhead, divide-free palette mixing drops hit-flash cost to ~1/10th of a frame on the 68000, and sound command `$10` (`playSFXWide()`) extends ADPCM-A addressing to samples 256–511.
3. **Immutable Byte-Hash ROM Registry & Automated QA (`v1.7.7`)**:
   - `tools/rom_registry.py` maintains `releases/rom-registry.json` with cryptographic hashes and build identities under a strict policy (`VERSIONING_POLICY.md`): **any byte change mandates a new version**, and `tools/make_release.py` refuses to overwrite a published release.
   - `tools/audit_release.py` validates EagleBIOS-only packaging, MAME software lists, and banked P-ROMs; `tools/mame_bats.py` generates per-stage launchers and video-recording steps; `make PERF=1` / `PERF=2` enables frame/VRAM telemetry.
4. **Honest Hardware Maturity Boundary**: Upstream explicitly notes `v1.7.7` is a WIP pre-release tested in MAME (`EagleBIOS`), with real MVS, AES, NeoSD, Darksoft, and burnt Neo Geo CD hardware verification still pending.

## Deep Dive 3: `sabino/DoomGeo` (June 2026) & Browser-Playable Arcade Delivery

[`sabino/DoomGeo`](https://github.com/sabino/DoomGeo) ([Rom Game, June 11, 2026](https://www.rom-game.fr/news/6848-doomgeo-aes.html)) illustrates two patterns directly useful to ROC Arcade:

- **Hardware-Native Data Compilation**: Rather than emulating a chunky framebuffer on a sprite-only arcade board, offline build tools compile Doom WAD geometry into Neo Geo sprite-control-block structures updated directly by the 68000 (currently null-audio only).
- **Zero-Install Browser Verification & Showcase**: Ships a GitHub Pages web player running a Freedoom-based ROM through **EmulatorJS/FBNeo** (wrapped inside an FBNeo-compatible `magdrop2` romset package so the arcade core boots the homebrew zip cleanly), alongside focused smoke-test ROMs that skip intros for deterministic capture.

## Actionable Lessons for ROC Arcade (`#28437`) & `doc/roc-arcade-program/`

1. **Adopt `make api-check` + Frozen Additive Host ABI Manifests**: Mirror `NeoGeoSDK`'s `docs/api/framework_v1.txt` check for ROC Arcade's host-platform C/Roc ABI so catalog games built against an earlier host version never silently break on upgrades.
2. **Adopt an Immutable Byte-Hash Catalog Registry (`rom-registry.json` Pattern)**: Mirror `NeoGeoSDK`'s `VERSIONING_POLICY.md` ("changed bytes always get a new version") and `audit_release.py` for ROC Arcade game bundles, ensuring every published build has an immutable hash, license manifest (separating engine vs. audio/voice assets), and clean-room dependency check.
3. **Require Intro-Skip Smoke-Test Entrypoints & Browser Previews**: Mirror `DoomGeo`'s intro-skip verification builds and browser-playable Wasm/EmulatorJS embeds so every ROC Arcade catalog title can be smoke-tested headlessly in CI and demoed instantly in a browser.
4. **Enforce Frame-Boundary Deferred Render & Sound Queues**: Mirror `NG_VRAM_DEFER` and `NG_SOUND_QUEUE` in ROC Arcade's host runtime so pure Roc `update` steps emit immutable draw/audio command batches applied once per frame boundary.

## Related Research Catalog Entries

- [Neo Geo MVS/AES & Capcom CPS-1/CPS-2 Arcade Hardware Architecture](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
- [Neo Geo FIX Layer & CPS Sprite Budget Contracts for ROC Arcade](./neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade.md)
- [MAME 0.285 to 0.289 & FBNeo / Fightcade (2026): C++20, Lua Plugins, CHD Preservation & GGPO Arcade Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
- [SGDK 2.11, XGM2, `rescomp` & 240p Test Suite MDFourier Calibration Contracts for ROC Arcade](./sgdk-211-xgm2-rescomp-and-240p-test-suite-mdfourier-calibration-contracts-for-roc-arcade-2026.md)
- [GBDK-2020 4.4, SDCC, RGBDS & GB Studio Homebrew Toolchains](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md)
- [MSX / MSX2 V9938, openMSX 21–22 & MSXgl 1.5: Standardized Slot ABI, VDP Blitter & Deterministic Replay for ROC Arcade](./msx-msx2-v9938-openmsx-21-to-22-and-msxgl-15-standardized-slot-abi-vdp-blitter-and-deterministic-replay-for-roc-arcade-2026.md)

## Living Roc Host ABI Cross-Reference

Retro arcade browser pipelines and ROC Arcade cartridges under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `e4feac179104`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
