# MSX / MSX2 (`V9938`), `openMSX 21`–`22`, and `MSXgl 1.5`: Standardized Slot ABI, VDP Command Blitter, and Deterministic Replay for ROC Arcade

- **Status:** Active research synthesis (`research-library-lane1-b153-v1`)
- **Lane:** Lane 1 — Games & Engines (`games-and-engines`)
- **Last Researched:** 2026-12-28
- **Next Refresh:** 2027-03-28
- **Tracking:** `Refs #20785`, `Refs #28437`
- **Relevance:** High — ROC Arcade Catalog (`#28437`), cartridge slot/mapper ABI design, hardware-accelerated 2D command-blitter contracts, in-process host UI vs. external launcher trade-offs, and deterministic reverse/replay testing.

## 1. Executive Summary

Introduced in 1983 by ASCII Corporation and Microsoft as a cross-vendor home-arcade computer standard, **MSX** (and its 1985 **MSX2** successor built around the Yamaha **V9938** VDP) pioneered a hardware-agnostic software contract: cartridges from Konami, Hudson, and Compile could run across dozens of competing hardware manufacturers (Sony, Panasonic, Philips, Toshiba, Yamaha) because the platform standardized a 4-slot memory-mapped page architecture (`PSLOT=0..3`), BIOS-mediated I/O port indirection, and uniform video/audio chips ([V9938 Programmer's Guide](https://agelabs.pro/rs/Documentation/V9938-programmers-guide.pdf); [Nocash Portar MSX Tech Doc](https://problemkaputt.de/portar.htm)).

In 2025–2026, the MSX preservation and homebrew ecosystem reached three notable milestones:

- **`openMSX 21.0` (Sep 26, 2025) and `openMSX 22.0` (Oct 28, 2026):** Replaced the legacy external frontend (`Catapult`) with an integrated in-process GUI after out-of-process state synchronization proved brittle, added a synthetic **TCP/IP UNAPI** network device, improved flash-chip emulation accuracy, hardened shader error handling, and paired cycle-accurate `V99x8` screensplit timing and NukeYKT's `YM2413` OPLL emulation with deterministic reverse/rewind replay and Tcl automation ([openMSX Releases](https://github.com/openMSX/openMSX/releases/); [openMSX Release History](https://github.com/openMSX/openMSX/blob/master/doc/release-history.txt)).
- **`MSXgl 1.3.0` → `1.5.0` (Oct 2025 – mid-2026):** Modern C homebrew SDK targeting MSX1/MSX2/MSX2+/turboR upgraded to **SDCC 4.6**, added an **openMSX Tcl script communication module**, `NDP` PSG music replay, cartridge-to-disk saving (`Disk_Save`), zero-wrapper inline BIOS calls, `Popolon`'s 16 MB SCC mapper support, and an automated `CheckVersion` build gate ([Aoineko / MSXgl Releases](https://bsky.app/profile/aoinekofr.bsky.social)).
- **Direct architectural lessons for ROC Arcade (`#28437`):** MSX demonstrates why capability-probed host contracts (BIOS port tables + version checks), asynchronous 2D blitter command queues (`V9938` `HMMM`/`LMMM`/`LINE`), in-process host debuggers (rather than split IPC launcher GUIs), and deterministic reverse-replay hooks make a multi-target arcade platform resilient across decades.

---

## 2. Hardware Architecture & Cross-Vendor ABI

### 2.1 Memory-Mapped Slot Architecture & BIOS Indirection

Unlike single-vendor consoles with hardwired memory maps, MSX divides its Z80 64 KB address space into four 16 KB pages mapped across four primary slots (`PSLOT=0..3`, expandable into 4 sub-slots each for up to 16 logical slots). A typical MSX2 configuration places 48 KB of system ROM (BIOS, BASIC, and SUB-ROM) in `PSLOT=0`, cartridge slots in `PSLOT=1` and `PSLOT=2`, and 128 KB–512 KB of RAM + Disk ROM in `PSLOT=3` ([Nocash Portar MSX Tech Doc](https://problemkaputt.de/portar.htm)).

Critically, MSX forbids hardcoding VDP I/O port numbers: Main-ROM addresses `0006h` and `0007h` publish the active VDP read/write base ports so software runs unmodified on both internal MSX2 VDPs (`98h`–`9Bh`) and external MSX2 upgrade cartridges (`88h`–`8Bh`). This is an early blueprint for host-injected capability tables in fantasy consoles and ROC Arcade hosts.

### 2.2 `V9938` VDP & Hardware Command Blitter (MSX2)

Co-developed by ASCII, Microsoft, and Yamaha as a backwards-compatible upgrade to Texas Instruments' `TMS9918A`, the **V9938** pairs 16 KB–128 KB of VRAM (plus optional 64 KB expansion RAM) with 9-bit RGB palette registers (512 colors, 16 simultaneous in paletted modes), Sprite Mode 2 (per-line sprite coloring and higher horizontal sprite density than MSX1's 4-per-line Sprite Mode 1), horizontal line interrupts (`IE1` in `R#0`), and a **hardware X-Y command engine** ([V9938 Application Manual](https://map.grauw.nl/resources/video/v9938/v9938.xhtml); [V9938 Programmer's Guide](https://agelabs.pro/rs/Documentation/V9938-programmers-guide.pdf)):

- **High-speed byte-aligned blits:** `HMMC` (CPU→VRAM), `HMMM` (VRAM→VRAM rectangle copy), `HMMV` (VDP→VRAM solid fill), and `YMMM` (VRAM→VRAM vertical move).
- **Logical pixel-level ops (with ROPs / transparency):** `LMMC` (CPU→VRAM), `LMCM` (VRAM→CPU), `LMMM` (VRAM→VRAM), `LMMV` (VDP→VRAM), plus `LINE`, `SRCH` (color search), `PSET`, and `POINT`.
- **Trade-off:** Offloading rectangle copies and fills to the VDP freed the 3.58 MHz Z80 for game logic, but because `HMMM` requires byte-aligned coordinates and `LMMM` runs slower pixel-by-pixel, MSX2 action games frequently suffered choppy 8-pixel scrolling unless carefully synchronized with VDP status polling and `V9958` (MSX2+) hardware horizontal scroll registers.

### 2.3 Audio Expansion & Cartridge-Resident Sound (`AY-3-8910`, Konami `SCC`, `YM2413`)

Base MSX ships a 3-channel `AY-3-8910` PSG. Because the cartridge bus exposes analog audio mixing pins directly into the system output, publishers shipped custom sound chips _inside game cartridges_—most famously **Konami's SCC** (Sound Creative Chip), which combined ROM bank-switching with a 5-channel wavetable synthesizer, alongside Yamaha's **YM2413** (OPLL, MSX-MUSIC) FM expansion ([The MSX Sound: Konami's SCC, Dec 2026](https://wagenheimer.com/blog/the-msx-sound-konami-scc-chip-and-the-msxscope); [openMSX Release History](https://github.com/openMSX/openMSX/blob/master/doc/release-history.txt)).

---

## 3. Current Ecosystem State (2025–2026)

### 3.1 `openMSX 21.0` & `22.0` (Preservation & Host Architecture)

| Capability                | `openMSX 21.0` (2025-09-26) → `22.0` (2026-10-28)                                                                                                                          | ROC Arcade Relevance                                                                                                                                                                                                                                                                                  |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **UI Architecture**       | Replaced out-of-process `Catapult` frontend with an **in-process integrated GUI** and integrated debugger GUI; shader failures degrade cleanly instead of corrupting video | Strong evidence against split IPC launcher/emulator UIs for ROC Arcade hosts (matches [Dear ImGui 1.93](./dear-imgui-192-to-193-2025-2026-dynamic-fonts-imtexturedata-imdrawlist-rework-implot-10-sdl3-gpu-and-dear-imgui-rs-022-vs-egui-038-for-roc-arcade-2026.md) single-process overlay patterns) |
| **Determinism & Replay**  | Full deterministic **reverse/rewind** & TAS replay engine (live scrubbing backward in time + replay files)                                                                 | Validates snapshot-plus-input-log architecture (similar to [BizHawk Greenzone](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md))                                                                                   |
| **Hardware Accuracy**     | `V99x8` screensplit timing fixes (`Psycho World`, `Hydefos`, `Space Manbow`), NukeYKT `YM2413` OPLL core, accurate flash-chip emulation (Laurens Holst)                    | Demonstrates how raster-split timing bugs only surface under cycle-accurate verification suites                                                                                                                                                                                                       |
| **Synthetic Peripherals** | Synthetic **TCP/IP UNAPI** device in `openMSX 22.0` for testing networked MSX software                                                                                     | Useful model for sandboxed virtual network/leaderboard peripherals exposed over a minimal host ABI                                                                                                                                                                                                    |
| **Scripting & CI Bridge** | Embedded **Tcl console/script interface** (directly targeted by `MSXgl 1.3.2+` debug bridge)                                                                               | Enables automated cartridge regression tests and memory assertions without manual UI interaction                                                                                                                                                                                                      |

### 3.2 `MSXgl 1.3`–`1.5.0` (Modern C Homebrew Toolchain)

Created by Aoineko (`aoineko-fr/MSXgl`), `MSXgl` is the dominant modern C library for MSX1/MSX2/MSX2+/turboR development ([Aoineko / MSXgl](https://bsky.app/profile/aoinekofr.bsky.social)):

- **`MSXgl 1.5.0` (mid-2026):** Upgraded compiler backend to **SDCC 4.6** for tighter Z80 codegen, added RAM page-3 interrupt handlers, Kanji-ROM support, and BIOS compiled MML playback.
- **`MSXgl 1.4.0`–`1.4.2`:** Added zero-wrapper inline BIOS calls, `CheckVersion` build-time minimum-MSX guard, Konami-style game signature module, and experimental support for Popolon's 16 MB SCC mapper.
- **`MSXgl 1.3.0`–`1.3.2` (Oct 2025):** Added `NDP` PSG music replayer, **openMSX Tcl communication module** (for automated profiling/debugging from C), `Disk_Save` for persisting save data from ROM cartridges, lightgun support, and `.LIB` static library output.
- **License boundary:** `MSXgl` is distributed under **CC BY-SA 4.0** ([FredyGames License Registry](https://fredygames.com/licenses/)). Because CC BY-SA 4.0 is a share-alike content license rather than a standard permissive software license (MIT/Apache-2.0), ROC Arcade must treat `MSXgl` strictly as a reference/study artifact and **never** vendor or copy `MSXgl` code into MIT/Apache-2.0 ROC host or cartridge libraries.

---

## 4. Failure Modes & Cross-Platform / Wasm / Android Implications

1. **Out-of-process GUI desync (solved in `openMSX`):** The `openMSX` team explicitly noted in `release-history.txt` that separating the GUI (`Catapult`) from the emulation core made synchronizing state across processes disproportionately hard. ROC Arcade's host shell should keep debugger overlays, cartridge picker, and replay controls in-process with the runtime.
2. **Hardcoded hardware addresses vs. capability tables:** MSX games that bypassed `0006h`/`0007h` BIOS port discovery broke on external V9938 cartridges and non-standard clones. ROC Arcade cartridges should query host capabilities (resolution, audio channels, persistent storage, network/leaderboard hooks) exclusively through a versioned host capability struct—mirroring `MSXgl`'s `CheckVersion` guard.
3. **Browser & mobile distribution (`WebMSX` / OpenGL floor):** `openMSX` dropped pre-OpenGL 2 systems, while browser MSX preservation relies on JS/Wasm hosts such as `WebMSX` (`webmsx.org`). For ROC Arcade, keeping the 2D VDP/blitter command buffer small and self-contained (like `V9938` `HMMM`/`LMMM` commands) allows clean lowering to WebGPU/WebGL2/SDL3-GPU and Android Vulkan without platform-specific shaders.
4. **Share-alike license contamination:** `MSXgl`'s `CC BY-SA 4.0` and `openMSX`'s `GPLv2` require clean-room separation from MIT/Apache-2.0 ROC Arcade host code.

---

## 5. Concrete Actionable Ideas for ROC Arcade (`#28437`)

1. **Capability-Probed Cartridge Manifest (`CheckVersion` pattern):** Require every ROC Arcade cartridge to declare minimum host ABI version and required optional peripherals (e.g., persistent save slot, wavetable synth, virtual network/leaderboard) so older hosts display a clear compatibility error instead of failing mid-frame.
2. **Command-Queue 2D Blitter Contract (`V9938`-inspired):** Expose a small, deterministic 2D command list (`BLIT_RECT`, `FILL_RECT`, `LINE`, `PALETTE_SWAP`) between pure Roc cartridges and the Rust/Zig host renderer so software/headless CI renderers and GPU hosts produce bit-identical golden frames.
3. **In-Process Host Overlay + Scriptable Replay Harness:** Follow `openMSX 21`–`22`'s lesson by keeping the ROC Arcade debugger, reverse-rewind scrubber, and automated test bridge in-process rather than splitting them into a separate IPC launcher process.

---

## 6. Related Catalog Entries

- [Commodore 64 (VIC-II, SID, VICE 3.9–3.10 & Oscar64/KickAssembler)](./commodore-64-vic-ii-sid-6581-8580-vice-39-310-and-oscar64-kickassembler-homebrew-lessons-for-roc-arcade-2026.md)
- [PC Engine / TurboGrafx-16 (HuC6280 MMU, VDC, Wavetable PSG & HuC/PCEAS)](./pc-engine-turbografx16-huc6280-mmu-vdc-wavetable-psg-and-huc-pceas-homebrew-architecture-lessons-for-roc-arcade-2026.md)
- [SNES (PVSnesLib 4.8.0) & Sega Mega Drive (SGDK 2.11)](./snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)
- [GBDK-2020 4.4, SDCC, RGBDS & GB Studio Homebrew Toolchains](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md)
- [Furnace Tracker 0.6.8–0.7 Multi-System Arcade Sound Chips & VGM Pipeline](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md)
- [BizHawk 2.10–2.11.1 Waterbox Determinism, TAStudio Greenzone & Lua Automation](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md)
- [Dear ImGui 1.92–1.93 & dear-imgui-rs 0.22 vs. egui 0.38](./dear-imgui-192-to-193-2025-2026-dynamic-fonts-imtexturedata-imdrawlist-rework-implot-10-sdl3-gpu-and-dear-imgui-rs-022-vs-egui-038-for-roc-arcade-2026.md)
- [Uxn / Varvara 16-bit Virtual Machine & ROM Ecosystem](./uxn-varvara-16bit-virtual-machine-and-rom-ecosystem-2026.md)

## 7. Primary Sources

1. [openMSX Releases (`openMSX 21.0` & `22.0`) — GitHub](https://github.com/openMSX/openMSX/releases/)
2. [openMSX `doc/release-history.txt` (`21.0` 2025-09-26 & `22.0` 2026-10-28) — GitHub](https://github.com/openMSX/openMSX/blob/master/doc/release-history.txt)
3. [Aoineko (`MSXgl 1.3.0`–`1.5.0` Release Notes) — Bluesky](https://bsky.app/profile/aoinekofr.bsky.social)
4. [V9938 Application Manual — MSX Assembly Page](https://map.grauw.nl/resources/video/v9938/v9938.xhtml)
5. [V9938 Programmer's Guide — GR8BIT](https://agelabs.pro/rs/Documentation/V9938-programmers-guide.pdf)
6. [Portar MSX Technical Documentation (Memory Map, Slots & VDP Ports) — Nocash](https://problemkaputt.de/portar.htm)
7. [The MSX Sound: Konami's SCC Chip & MSXScope](https://wagenheimer.com/blog/the-msx-sound-konami-scc-chip-and-the-msxscope) (Dec 24, 2026)
8. [MSXgl CC BY-SA 4.0 License Attribution — FredyGames](https://fredygames.com/licenses/)
9. [20 Years of BrMSX (openMSX Replay Determinism Discussion) — MSX Resource Center](https://www.msx.org/news/en/20-years-of-brmsx)
