# Bandai WonderSwan, WonderSwan Color & SwanCrystal (1999–2002): NEC V30MZ Handheld Architecture, Dual-Orientation Ergonomics, 75.4 Hz Refresh, MiSTer FPGA, MesenCE/ares, Wonderful Toolchain, and ROC Arcade Lessons

- **Status**: Researched (`2026-12-30`)
- **Lane**: Research Library Lane 1 — Games & Engines
- **Primary Targets**: `roc-arcade` (`#28437`), `doc/roc-arcade-program/`, `id` / `launchpad` (browser/Android runtime pacing & input mapping)
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Next Refresh**: `2027-06-30` (track `WonderSwan_MiSTer` EEPROM persistence, `MesenCE` updates, and `Wonderful Toolchain` / `nileswan` hardware releases)

## Executive Summary

The **Bandai WonderSwan** family—original monochrome **WonderSwan** (March 1999), **WonderSwan Color** (2000), and **SwanCrystal** (November 2002)—was a Japan-exclusive 16-bit handheld lineage engineered under the design philosophy of Gunpei Yokoi's Koto Laboratory ("lateral thinking with withered technology") ([WonderSwan — Wikipedia (FR)](https://fr.wikipedia.org/wiki/WonderSwan), [WonderSwan — Wikipedia (ES)](https://es.wikipedia.org/wiki/WonderSwan), [Retro Replay 2026](https://retro-replay.com/best-wonderswan-emulators-for-android/)). Running a **3.072 MHz NEC V30MZ** (16-bit Intel 80186-compatible CPU) inside custom `ASWAN` / `SPHINX` / `SPHINX2` SoCs powered by a **single AA battery** (15–40 hours depending on model), the WonderSwan carved out ~8% of the Japanese handheld market through low cost, SquareSoft ports, and a signature **dual-orientation (landscape + portrait/tate) control layout** ([WonderSwan — Wikipedia (ES)](https://es.wikipedia.org/wiki/WonderSwan), [WSMan rev.7](https://trap15.dev/docs/wsman/)).

In 2026, WonderSwan preservation and homebrew tooling are remarkably mature: FPGA hardware cores run on **[MiSTer FPGA (`WonderSwan_MiSTer`)](https://github.com/MiSTer-devel/WonderSwan_MiSTer)** and **[Analogue Pocket (`openfpga-wonderswan`)](https://github.com/agg23/openfpga-wonderswan)**, high-accuracy software emulation is led by **[MesenCE](https://emulation.gametechwiki.com/index.php/Mesen)** (v2.2.1, June 2026—continuing Mesen 2 after Sour archived the upstream repo) and **[ares v148](https://ares-emu.net/)** (May 2026), and open-source homebrew thrives around the **[Wonderful Toolchain (`gcc-ia16` + `libws`)](https://github.com/WonderfulToolchain/awesome-wsdev)** and open-source **`nileswan`** flash cartridges.

For **ROC Arcade (`#28437`)**, WonderSwan complements our recent [Atari Lynx (1989) analysis](./atari-lynx-1989-handy-handheld-architecture-65sc02-mikey-suzy-sprite-scaling-blitter-variable-refresh-mister-fpga-felix-and-roc-arcade-lessons-2026.md) with three concrete platform-contract lessons: (1) **first-class orientation intent & symmetric X/Y input remapping** (solving tate/landscape switching automatically), (2) **non-60 Hz (75.4 Hz) display pacing & Dynamic Rate Control**, and (3) **deterministic link-port timing suspension** (disabling fast-forward/turbo when serial multiplayer is active).

## Hardware Architecture & Revision Lineage

### 1. System Specifications Across Revisions

| Attribute                | WonderSwan (1999)                                                                  | WonderSwan Color (2000)                                                  | SwanCrystal (Nov 2002)                                                                  |
| ------------------------ | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | --------------------------------------------------------------------------------------- |
| **SoC / CPU**            | `ASWAN` (`SPGY-1001`) — NEC V30MZ (16-bit 80186-compat) @ 3.072 MHz                | `SPHINX` (`SPGY-1002`) — NEC V30MZ @ 3.072 MHz                           | `SPHINX2` (`SPGY-1003`) — NEC V30MZ @ 3.072 MHz                                         |
| **Internal RAM**         | 16 KB shared VRAM/WRAM                                                             | 64 KB shared VRAM/WRAM                                                   | 64 KB shared VRAM/WRAM                                                                  |
| **Display**              | 2.1" reflective monochrome LCD (8 shades of gray, no backlight)                    | 2.8" reflective **FSTN** color LCD (no backlight)                        | 2.8" reflective **TFT** color LCD (sharper contrast, faster response, no contrast dial) |
| **Resolution & Colors**  | 224 × 144 px (8 gray levels)                                                       | 224 × 144 px (up to 241 simultaneous of 4,096 colors)                    | 224 × 144 px (up to 241 simultaneous of 4,096 colors)                                   |
| **Native Refresh Rate**  | ~75.4 Hz                                                                           | ~75.4 Hz                                                                 | ~75.4 Hz                                                                                |
| **Audio**                | 4-channel digital stereo (mono internal speaker; stereo via EXT headphone adapter) | 4-channel digital stereo (mono internal speaker; stereo via EXT adapter) | 4-channel digital stereo (mono internal speaker; stereo via EXT adapter)                |
| **Cartridge Capacity**   | Up to 128 Mbit (16 MB) + cart SRAM/EEPROM                                          | Up to 128 Mbit (16 MB) + cart SRAM/EEPROM                                | Up to 128 Mbit (16 MB) + cart SRAM/EEPROM                                               |
| **Power & Battery Life** | 1 × AA (~30–40 hours)                                                              | 1 × AA (~20 hours)                                                       | 1 × AA (~15 hours)                                                                      |
| **Weight (w/ battery)**  | ~110 g                                                                             | ~100 g                                                                   | ~95 g                                                                                   |

Sources: [WSMan rev.7](https://trap15.dev/docs/wsman/), [WonderSwan — Wikipedia (FR)](https://fr.wikipedia.org/wiki/WonderSwan), [WonderSwan Color — Wikipedia (FR)](https://fr.wikipedia.org/wiki/WonderSwan_Color), [SwanCrystal — Wikipedia (NL)](https://nl.wikipedia.org/wiki/SwanCrystal), [WonderSwan — Wikipedia (ES)](https://es.wikipedia.org/wiki/WonderSwan), [MiSTer-devel/WonderSwan_MiSTer](https://github.com/MiSTer-devel/WonderSwan_MiSTer).

### 2. Dual-Orientation Controls & Symmetry

Unlike the [Atari Lynx](./atari-lynx-1989-handy-handheld-architecture-65sc02-mikey-suzy-sprite-scaling-blitter-variable-refresh-mister-fpga-felix-and-roc-arcade-lessons-2026.md) (which offered ambidextrous flip and occasional 90° tate titles with awkward button reach), WonderSwan was engineered from day one for both **horizontal** and **vertical** play:

- **Two symmetric 4-button directional pads (`X1–X4` and `Y1–Y4`)** sit on the left half of the shell, paired with **`A`**, **`B`**, and **`Start`** on the right.
- In **horizontal (landscape) mode**, `X1–X4` act as the primary D-pad while `Y1–Y4` serve as auxiliary directional or action inputs.
- In **vertical (portrait/tate) mode** (rotated 90° counterclockwise—popular for vertical shoot-'em-ups and puzzle games), `Y1–Y4` become the bottom-left D-pad while `X1–X4` become the right-hand face buttons (with `A`/`B` reachable as shoulder/auxiliary inputs) ([agg23/openfpga-wonderswan](https://github.com/agg23/openfpga-wonderswan)).
- Because WonderSwan titles declare orientation behavior, modern FPGA cores (`WonderSwan_MiSTer` and `openfpga-wonderswan`) can offer an **Autorotate** mode that switches display orientation automatically when requested by the software ([MiSTer-devel/WonderSwan_MiSTer](https://github.com/MiSTer-devel/WonderSwan_MiSTer)).

### 3. 75.4 Hz Refresh Rate, Flicker & Power Trade-Offs

- **75.4 Hz LCD cadence**: Running the reflective LCD at ~75.4 Hz (rather than 60 Hz) reduced perceived flicker on passive-matrix monochrome and FSTN panels while keeping power draw low enough for 15–40 hours on a single AA cell.
- **Ghosting vs. response time**: The original FSTN color LCD on WonderSwan Color suffered from noticeable motion blur and narrow viewing angles; the 2002 **SwanCrystal** replaced FSTN with a reflective **TFT** LCD (similar to Game Boy Color), sharpening contrast and cutting pixel ghosting at the cost of ~5 hours of battery life ([WonderSwan — Wikipedia (ES)](https://es.wikipedia.org/wiki/WonderSwan)).
- **Software flicker tricks**: Several commercial games alternate sprites or layers across frames to simulate transparency or extra shades; on modern low-persistence OLED/LCD displays this produces harsh flicker, requiring 2- or 3-frame **Flickerblend** post-processing in FPGA and software cores ([MiSTer-devel/WonderSwan_MiSTer](https://github.com/MiSTer-devel/WonderSwan_MiSTer), [agg23/openfpga-wonderswan](https://github.com/agg23/openfpga-wonderswan)).

### 4. Boot ROMs, Internal EEPROM & EXT Serial Port

- **Internal Boot ROMs (IPL)**: Both WonderSwan (4 KB) and WonderSwan Color (8 KB) contain internal boot ROMs that display a personalized splash screen (reading the owner's name and birthdate from internal EEPROM) and run a cartridge unlock handshake before jumping to cartridge code ([MiSTer-devel/WonderSwan_MiSTer](https://github.com/MiSTer-devel/WonderSwan_MiSTer), [awesome-wsdev](https://github.com/WonderfulToolchain/awesome-wsdev)).
- **EXT Port**: A single multi-purpose port handles stereo headphones (via adapter) and 2-player serial link cables at **9,600 baud**, **38,400 baud**, or **192,000 baud** (SoC test mode) ([MiSTer-devel/WonderSwan_MiSTer](https://github.com/MiSTer-devel/WonderSwan_MiSTer)).
- **WonderWitch (2000)**: Bandai/Qute shipped an official retail homebrew development kit (**WonderWitch**) bundling a flash cartridge, serial link cable, and `FreyaBIOS`/`FreyaOS` runtime, spawning an early indie scene (including _Judgement Silversword_) ([awesome-wsdev](https://github.com/WonderfulToolchain/awesome-wsdev)).

## Preservation, FPGA & Emulation Landscape (2026)

### 1. MiSTer FPGA (`WonderSwan_MiSTer`) & Analogue Pocket (`openfpga-wonderswan`)

- **[MiSTer-devel/WonderSwan_MiSTer](https://github.com/MiSTer-devel/WonderSwan_MiSTer)** (created by Robert Piep):
  - **Requirements**: Any SDRAM module + verified boot ROMs: `boot.rom` (4 KB WS, `SHA-1 4015BCACEA76BB0B5BBDB13C5358F7E1ABB986A1`, `MD5 54B915694731CC22E07D3FB8A00EE2DB`) and `boot1.rom` (8 KB WSC, `SHA-1 C5AD0B8AF45D762662A69F50B64161B9C8919EFB`, `MD5 880893BD5A7D53FFF826BD76A83D566E`).
  - **Capabilities**: Plays nearly the entire official library (only _Chō Denki Card Battle: Yōfu Makai Kikuchi Shūgo_ is listed as non-working); 4 savestate slots (SDCard or RAM), 20 s rewind (~0.5% slowdown, disables pause-on-OSD), 2.5× FastForward, CPU Turbo, 90°/270° rotation + Autorotate, 2–3 frame Flickerblend.
  - **75.4 Hz vs. 60 Hz Sync**: Offers either native **75.4 Hz** (`Sync core to Video -> On` recommended after reset/savestate/pause/FF) or **60 Hz compatibility mode** (choosing between tearing or triple-buffered extra latency).
  - **Serial Link Cable**: Routes EXT UART via either **Internal HPS UART** (`9600`/`38400`/`192000` baud) or **SNAC** (`USER_IN[2]` RX, open-drain `USER_OUT[1]` TX—requires 3.3 V buffered adapter; never wire an original console directly to FPGA pins). Automatically **suspends FastForward and CPU Turbo** whenever the serial port is enabled to preserve link timing.
  - **Known Gap**: Internal EEPROM (name/birthdate) is not persisted to SDCard.
- **[agg23/openfpga-wonderswan](https://github.com/agg23/openfpga-wonderswan)** (Analogue Pocket): Ports Piep's core with Sleep+Wake Memories and explicit horizontal vs. vertical X/Y-to-Pocket button mappings. Because the Analogue Pocket panel cannot exceed ~62 Hz (60 Hz on Dock), users must choose between 60 Hz tearing or triple-buffered frame dropping/latency.

### 2. Software Emulation: MesenCE, ares, Mednafen & Android

- **[MesenCE](https://emulation.gametechwiki.com/index.php/Mesen)** (`GPL-3.0`, v2.2.1 June 2026): Following the archival of Sour's original Mesen 2 repo (last build July 2025), **MesenCE** became the official community-and-Sour-maintained continuation in June 2026. It is the **recommended WonderSwan/Color development emulator** in [awesome-wsdev](https://github.com/WonderfulToolchain/awesome-wsdev) thanks to its cycle-accurate timing, built-in debugger, and profiler ([Best Retro Gaming Emulators 2026](https://www.retrotechlab.com/the-best-retro-gaming-emulators-10-essential-picks-guide/)).
- **[ares v148](https://ares-emu.net/)** (`ISC`, May 30, 2026; see [ares catalog entry](./ares-multi-system-preservation-emulator-2026.md)): High-accuracy WonderSwan/Color core featuring **Dynamic Rate Control** (smoothly synchronizing audio and video when 75.4 Hz content runs on 60 Hz displays), run-ahead latency reduction, and `slang-shaders`.
- **Mednafen (`GPL-2.0`) & Forks**: Supports serial port emulation and debugging; powers **BizHawk** (Lua scripting/TAS), `wf-mednafen` (Wonderful Toolchain debugger fork), and **Android** frontends (**RetroArch Beetle Cygne**, **Lemuroid**, **WonderDroid Ultra / X**) ([awesome-wsdev](https://github.com/WonderfulToolchain/awesome-wsdev), [Retro Replay 2026](https://retro-replay.com/best-wonderswan-emulators-for-android/)).

### 3. Modern Homebrew & Open-Source Hardware (`Wonderful Toolchain`)

The WonderSwan homebrew community maintains an unusually clean, modern open-source stack curated in [WonderfulToolchain/awesome-wsdev](https://github.com/WonderfulToolchain/awesome-wsdev):

- **Compiler & SDK**: **Wonderful** (`gcc-ia16`-based C/ASM toolchain targeting both native WonderSwan and WonderWitch), **`libws`** / **`libwsx`** (zlib-licensed HAL and decompressors), `SuperFamiconv` (tile/map converter), and `AthenaOS` (open-source `FreyaBIOS`/`FreyaOS` re-implementation).
- **Open-Source Cartridges & Capture**: **`nileswan`** (GPLv3 open-source flash cartridge), **`Bandai2003`** (MIT Verilog mapper), **`mbc-unlock`** (CC0 VHDL boot handshake), and **`swancolorHD`** (GPL-3.0 FPGA screen capture).

## Failure Modes, Cross-Platform / Wasm / Android Implications

1. **60 Hz Display Mismatch (Web / Android / Docked Handhelds)**: Fixed-60 Hz monitors, browsers (`requestAnimationFrame` on 60 Hz panels), and Analogue Pocket cannot display 75.4 Hz natively without either tearing, dropped frames (~15.4 frames/sec dropped under triple buffering), or audio pitch drift unless **Dynamic Rate Control** or variable refresh rate (VRR / 120–144 Hz host pacing) is used.
2. **Portrait/Landscape Input Confusion on Touch & Gamepads**: Mapping 11 WonderSwan buttons (`X1–X4`, `Y1–Y4`, `A`, `B`, `Start`) onto standard 4-face-button controllers or Android touch overlays breaks immediately if a game expects portrait orientation while the host stays in landscape ([Retro Replay 2026](https://retro-replay.com/best-wonderswan-emulators-for-android/)). Per-game orientation metadata and automatic axis/button rotation are mandatory for playable UX.
3. **Wasm & Android Performance**: At 3.072 MHz (16-bit 80186-class) and 224×144 resolution, WonderSwan emulation is lightweight on both Android (Beetle Cygne / WonderDroid) and WebAssembly; the real UX bottlenecks are **orientation switching, integer scaling, flickerblending, and audio-video rate control** rather than CPU cost.

## Concrete Relevance & Actionable Ideas for ROC Arcade (`#28437`)

Comparing WonderSwan against [Atari Lynx](./atari-lynx-1989-handy-handheld-architecture-65sc02-mikey-suzy-sprite-scaling-blitter-variable-refresh-mister-fpga-felix-and-roc-arcade-lessons-2026.md), [Butano GBA](./butano-modern-cpp20-gba-homebrew-engine-zero-heap-pools-fixed-point-hdma-and-mgba-workflow-for-roc-arcade-2026.md), and [Playdate OS 3](./playdate-os3-folders-and-tls-cert-expiry-lessons-for-roc-arcade-starter.md) yields four high-leverage design rules for ROC Arcade:

1. **Declarative Orientation Intent + Symmetric Input Remapping**: Allow ROC Arcade titles to declare `orientation: Landscape | PortraitLeft | PortraitRight | Dual` in their manifest (or emit an orientation-change signal like WonderSwan's autorotate), letting browser, Android, and desktop hosts rotate the viewport and remap directional/action bindings automatically.
2. **Decoupled Simulation Rate & Dynamic Rate Control**: Standardize ROC Arcade's host frame loop around explicit target Hz (e.g., 60 Hz default, with optional 75 Hz or custom cadence support) and provide a reusable Dynamic Rate Control / accumulator policy so non-60 Hz retro-inspired titles never drift audio or tear on 60 Hz displays.
3. **Lockstep/Link-Mode Timing Guardrails**: Mirror `WonderSwan_MiSTer`'s automatic suspension of FastForward and CPU Turbo whenever networked/serial multiplayer is active—ROC Arcade hosts should automatically disable speed multipliers, rewind, and frame-skip overrides during multiplayer sessions.
4. **Optional Flickerblend Post-Process Pass**: Provide a lightweight optional 2-frame blend toggle in the ROC Arcade compositor for retro monochrome/LCD-style titles that rely on alternating-frame transparency or dithering.

## Facts vs. Vendor Claims vs. Open Questions

- **Verified Facts**: ASWAN/SPHINX/SPHINX2 NEC V30MZ @ 3.072 MHz, 16 KB (WS) / 64 KB (WSC/SwanCrystal) RAM, 224×144 LCD (monochrome → FSTN → TFT), ~75.4 Hz refresh, 1×AA battery life, `WonderSwan_MiSTer` boot ROM checksums and serial/SNAC behavior, Analogue Pocket ~62 Hz panel limit, `MesenCE` v2.2.1 (June 2026) transition, `ares` v148 (May 2026), and `Wonderful Toolchain` (`gcc-ia16`, `libws`, `nileswan`).
- **Open Questions / Gaps for Next Refresh**: Persistence roadmap for internal EEPROM in `WonderSwan_MiSTer`; WebAssembly build status of `MesenCE` or Rust WonderSwan cores for zero-install browser play.

## Primary Citations

- [MiSTer-devel/WonderSwan_MiSTer — FPGA Core Documentation & Checksums](https://github.com/MiSTer-devel/WonderSwan_MiSTer)
- [agg23/openfpga-wonderswan — Analogue Pocket Core & Control Mapping](https://github.com/agg23/openfpga-wonderswan)
- [WonderfulToolchain/awesome-wsdev — Curated WonderSwan Dev & Hardware Index](https://github.com/WonderfulToolchain/awesome-wsdev)
- [WSMan rev.7 — WonderSwan Hardware Reference](https://trap15.dev/docs/wsman/)
- [Mesen / MesenCE — Emulation General Wiki (Nov 2026)](https://emulation.gametechwiki.com/index.php/Mesen)
- [ares — Multi-System Preservation Emulator (v148, May 2026)](https://ares-emu.net/)
- [Retro Replay — Best WonderSwan Emulators for Android (2026)](https://retro-replay.com/best-wonderswan-emulators-for-android/)
- [WonderSwan — Wikipedia (FR)](https://fr.wikipedia.org/wiki/WonderSwan) | [WonderSwan Color — Wikipedia (FR)](https://fr.wikipedia.org/wiki/WonderSwan_Color) | [WonderSwan — Wikipedia (ES)](https://es.wikipedia.org/wiki/WonderSwan) | [SwanCrystal — Wikipedia (NL)](https://nl.wikipedia.org/wiki/SwanCrystal)
