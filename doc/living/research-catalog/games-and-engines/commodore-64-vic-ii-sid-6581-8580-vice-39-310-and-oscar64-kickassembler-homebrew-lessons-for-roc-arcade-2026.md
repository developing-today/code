# Commodore 64 (`VIC-II`, `SID 6581`/`8580`, `VICE 3.11` Dec 2026 & `Oscar64` Homebrew): Raster-Line Interrupts, Sprite Multiplexing & Analog-Filter Synth Lessons for ROC Arcade (`#28437`)

- **Slug**: `commodore-64-vic-ii-sid-6581-8580-vice-39-310-and-oscar64-kickassembler-homebrew-lessons-for-roc-arcade-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Related Items**: [`amiberry-80-to-86-2026-multithreaded-68k-cpu-exact-fpu-android-native-ui-host-tools-210-security-and-gplv3-boundary-for-roc-arcade-2026.md`](./amiberry-80-to-86-2026-multithreaded-68k-cpu-exact-fpu-android-native-ui-host-tools-210-security-and-gplv3-boundary-for-roc-arcade-2026.md), [`llvm-mos-modern-c-cpp23-6502-and-nes-homebrew-toolchains-2026.md`](./llvm-mos-modern-c-cpp23-6502-and-nes-homebrew-toolchains-2026.md), [`furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md`](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md), [`famistudio-44-to-455-2025-2026-nes-chiptune-daw-sound-engine-dpcm-bank-switching-vgm-and-android-16kb-2026.md`](./famistudio-44-to-455-2025-2026-nes-chiptune-daw-sound-engine-dpcm-bank-switching-vgm-and-android-16kb-2026.md), [`retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md`](./retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md), [`roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md`](./roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Executive Summary

The Commodore 64 (`MOS 6510` at `1.023 MHz` NTSC / `0.985 MHz` PAL, `64 KB` RAM, `VIC-II` video, and `SID` `6581`/`8580` audio) remains one of the clearest case studies in how tightly specified, hardware-enforced constraints spark decades of arcade and demoscene craftsmanship ([MOS 6581 — Wikipedia](https://en.wikipedia.org/wiki/MOS_Technology_6581), [C64 OS VIC-II Timing](https://c64os.com/post/flitiming1)). Unlike passive framebuffers, the `VIC-II` arbitrates DRAM access with the CPU, drives a private 4-bit color bus alongside the 8-bit system bus, and exposes **programmable raster-line interrupts** that let games multiplex 8 hardware sprites into dozens of on-screen objects. Meanwhile, Bob Yannes's **Sound Interface Device (`SID`)** paired 3 digital oscillators (triangle, sawtooth, 12-bit variable pulse, noise, ring modulation, hard sync, ADSR) with a shared resonant multimode analog filter ([VGMPF MOS 6581](https://www.vgmpf.com/Wiki/index.php?title=MOS_Technology_6581), [Soundtracker Museum](https://www.soundtracker-museum.com/stories/how_chips_work.php)).

In late 2026, the preservation and homebrew ecosystem is actively advancing: **`VICE 3.11`** shipped on **December 24, 2026** (GTK3 & SDL2 builds for Linux, Windows, and Apple Silicon/Intel macOS; GPLv2+) with `reSID` anti-aliasing dithering, `6581` filter DC-offset/ringing fixes, DAC leakage modeling, `USBSID-Pico` hardware support, and runtime `.vpl` palette loading ([VICE Home](https://vice-emu.sourceforge.io/), [VICE NEWS](https://vice-emu.sourceforge.io/NEWS)). Alongside cycle-accurate `Denise` (with PAL shaders and RunAhead) and whole-program C compilers like **`Oscar64`** ([`drmortalwombat/oscar64`](https://github.com/drmortalwombat/oscar64/discussions)), C64 architecture directly informs ROC Arcade (`#28437`) on **declarative raster-band hooks**, **expressive 3-voice subtractive synth primitives**, and **deterministic audio-chip revision contracts**.

## Architecture & Evolution

1. **`MOS 6510` + `VIC-II` Shared-Bus Real-Time Arbitration**:
   - The `VIC-II` (`320×200` hires / `160×200` multicolor, 16 fixed colors, 8 hardware sprites, hardware fine scrolling) acts as the real-time bus master: it sequences `/RAS`/`/CAS` DRAM refresh and lowers `AEC` on the low clock phase so video fetches never stall ([C64 OS VIC-II Timing](https://c64os.com/post/flitiming1)).
   - Uniquely, the `VIC-II` has a **12-bit data bus**—combining the 8-bit main bus with a private 4-bit bus (`D8`–`D11`) wired directly to dedicated color RAM.
   - **Badlines & Raster Interrupts**: Every 8th scanline, the `VIC-II` halts the `6510` (via `BA`, waiting up to 3 cycles for a read access) to fetch 40 character pointers. Four hardware interrupt sources—most notably **programmable raster-line IRQs**—enable split-screen HUDs, per-band scrolling, and **sprite multiplexing** (reusing the 8 hardware sprite slots vertically down the screen) ([VIC-II Technical Article](https://pc.sux.org/files/vic-article_html_engl_vic_article_1.pdf), [C64 OS VIC-II Timing](https://c64os.com/post/flitiming1)).
2. **`SID` (`MOS 6581` vs. `MOS 8580`) Mixed-Signal Synthesizer**:
   - **3 Voices**: 16-bit frequency resolution (`65,536` steps up to ~`3848 Hz`), 4 waveforms (triangle, sawtooth, 12-bit pulse width in `4,096` steps, white noise) plus combined waveforms, per-voice **ADSR** envelopes, **ring modulation** (triangle-based), and **hard sync** between oscillators ([VGMPF MOS 6581](https://www.vgmpf.com/Wiki/index.php?title=MOS_Technology_6581), [Soundtracker Museum](https://www.soundtracker-museum.com/stories/how_chips_work.php)).
   - **Shared Analog Filter & Side Channels**: One resonant multimode analog filter (low-pass, band-pass, high-pass, and combinable notch), external audio input, two 8-bit paddle/mouse ADCs, and readable Voice 3 oscillator/envelope registers commonly repurposed as an RNG or modulation LFO ([MOS 6581 — Wikipedia](https://en.wikipedia.org/wiki/MOS_Technology_6581)).
   - **Hardware Revision Divergence**: The original 12V NMOS **`6581`** (1982–1991) had non-linear filter distortion and DC-offset clicks on master-volume writes—which musicians exploited as an unofficial **4th 4-bit PCM digi voice**. The 9V HMOS-II **`8580`** (1986–1993) fixed filter consistency and eliminated distortion, making 6581 digi samples nearly silent without a resistor mod ([VGMPF MOS 6581](https://www.vgmpf.com/Wiki/index.php?title=MOS_Technology_6581)).
3. **2025–2026 Emulation & Homebrew Ecosystem**:
   - **`VICE 3.11` (`2026-12-24`, GPLv2+)**: Refines `reSID` with aliasing dithering, `6581` filter DC-offset/ringing fixes, DAC leakage, equalized `6581`/`8580` volume scaling, `USBSID-Pico` support, optional warpmode soundchip skipping, and runtime `.vpl` palette discovery ([VICE NEWS](https://vice-emu.sourceforge.io/NEWS)).
   - **`Denise`**: Cycle-accurate C64 + Amiga emulator offering CRT/PAL shaders and RunAhead latency mitigation ([VITNO Denise](https://vitno.org/2023/09/21/denise-c64-amiga-emulator-with-pal-shader-and-runahead/)).
   - **`Oscar64` (GPL)**: Whole-program optimizing C compiler (`#pragma compile`, `#pragma region`) targeting `6502`/C64 (plus VIC-20/C128/NES stubs) with inline assembly, EasyFlash banking, and p-code output; community benchmarks (e.g., SCONNEX, Aug 2025) reported ~2× speedup and 8 KB → 6 KB code shrinkage vs. `cc65`/`vbcc` ([VCFed Oscar64](https://forum.vcfed.org/index.php?threads/experimenting-with-oscar64-c-compiler-it-generates-very-fast-6502-code.1254041/), [`drmortalwombat/oscar64`](https://github.com/drmortalwombat/oscar64/issues/242)).

## Design Trade-Offs & Failure Modes

| Dimension       | Commodore 64 (`VIC-II` + `SID`)                        | NES (`PPU` + `APU`) / PC Engine (`VDC` + `PSG`)            | ROC Arcade Design Lesson                                                          |
| :-------------- | :----------------------------------------------------- | :--------------------------------------------------------- | :-------------------------------------------------------------------------------- |
| Palette / Bus   | Fixed 16 colors; private 4-bit color bus (`D8`–`D11`)  | Programmable sub-palettes (NES 54 / PCE 512 RGB333)        | Fixed palettes unify visual identity; selectable `.vpl` LUTs aid accessibility    |
| Mid-frame hooks | Hardware **raster-line IRQs** + sprite multiplexing    | NES sprite-0 hit (fragile); PCE scanline IRQ               | Declarative per-scanline / band scroll + palette hooks beat manual IRQ races      |
| Audio synth     | 3-voice subtractive synth + **ADSR + resonant filter** | Fixed-duty pulse/triangle (NES) or 32-step wavetable (PCE) | Adding a shared multimode filter + ring mod/hard sync massively multiplies timbre |
| Revision drift  | `6581` vs. `8580` filter & digi-click incompatibility  | Minimal audio-revision drift                               | Pin exact synth DSP math in the ABI so carts never break across host versions     |

### Key Failure Modes

- **Badline Timing Jitter & Raster IRQ Collisions**: Because badlines steal CPU cycles every 8th scanline and 6510 instructions vary in cycle length, unstabilized raster IRQs jitter horizontally and break sprite-multiplexer splits—requiring double-IRQ stabilization in real C64 code.
- **Analog Revision & Filter Drift (`6581` vs. `8580`)**: Songs relying on `6581` filter overdrive or volume-register digi clicks sound broken or mute on `8580` (and vice versa), forcing modern emulators (`VICE`/`reSIDfp`) to maintain separate circuit-level filter models ([VGMPF MOS 6581](https://www.vgmpf.com/Wiki/index.php?title=MOS_Technology_6581)).
- **Licensing Boundary**: Both `VICE` (`GPLv2+`) and `reSID`/`reSIDfp`/`Oscar64` (`GPL`) are copyleft—any ROC Arcade host synth or palette/debugger feature must be clean-room implemented in Rust/Roc rather than linking GPL emulator code.

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `VICE 3.11` released `2026-12-24` (`vice-3.11.tar.gz`, `15.2 MB`) with `reSID` dithering, `6581` filter DC-offset/ringing fixes, DAC leakage, and `USBSID-Pico` support ([VICE Home](https://vice-emu.sourceforge.io/), [VICE Releases](https://sourceforge.net/projects/vice-emu/files/releases/)).
  - `SID` provides 3 voices with 16-bit pitch, 12-bit pulse width, ADSR, ring modulation, hard sync, and a shared LP/BP/HP resonant analog filter ([MOS 6581 — Wikipedia](https://en.wikipedia.org/wiki/MOS_Technology_6581), [VGMPF MOS 6581](https://www.vgmpf.com/Wiki/index.php?title=MOS_Technology_6581)).
  - `VIC-II` runs a 12-bit data bus (8-bit RAM + 4-bit color RAM), `320×200` / `160×200`, 16 colors, 8 hardware sprites, and hardware raster IRQs ([C64 OS VIC-II Timing](https://c64os.com/post/flitiming1)).
- **Community-Reported Benchmarks (Workload-Specific)**:
  - `Oscar64` whole-program C compilation (`-O2`) halved binary size/runtime (8 KB → 6 KB, ~2× faster on SCONNEX) compared to `cc65`/`vbcc`, at the cost of partial C99 compliance and manual `__interrupt` annotation when calling C from external assembly ([VCFed Oscar64](https://forum.vcfed.org/index.php?threads/experimenting-with-oscar64-c-compiler-it-generates-very-fast-6502-code.1254041/), [`oscar64#242`](https://github.com/drmortalwombat/oscar64/issues/242)).

## Cross-Platform, Wasm & Android Implications

- Emulating `6581` analog non-linear filters (`reSIDfp`) is far heavier per audio sample than digital wavetable/PSG synthesis; on Wasm and mobile (`id` Android), ROC Arcade's built-in synth should use a **deterministic, fixed-point or IEEE-754 clean-room digital state-variable filter (SVF)** inspired by the SID's topology (3 voices + ADSR + ring mod + hard sync + LP/BP/HP filter) rather than expensive analog circuit simulation.
- Runtime `.vpl` palette hot-swapping (as in `VICE 3.11`) translates cleanly to Wasm/Android accessibility themes and CRT shader presets without modifying cartridge binaries.

## Relevance to `developing-today/code` (ROC Arcade `#28437`)

- **SID-Inspired Subtractive Synth Option for ROC Arcade Audio ABI**: Pairing a 3–4 voice subtractive synth (triangle/saw/12-bit pulse/noise + per-voice ADSR + ring modulation + hard sync + shared resonant LP/BP/HP digital SVF) with deterministic fixed-rate parameter updates delivers massive timbral richness in a few dozen bytes of cartridge audio state—zero sample ROM bloat and zero `6581`/`8580` revision drift.
- **Declarative Raster-Band Hooks Instead of Cycle-Exact IRQs**: Give ROC Arcade cartridges an optional declarative per-scanline-band table (scroll offset, palette swap, sprite-band window) so games get classic C64 split-screen HUDs and parallax without badline/cycle-counting fragility.
- **Whole-Program Compilation Parallel**: `Oscar64`'s dramatic size/speed wins on 64 KB targets mirror why Roc's whole-program monomorphization and zero-runtime-bloat compilation fit constrained arcade cartridges.

## Primary Sources

- [VICE — The Versatile Commodore Emulator (`3.11`, Dec 24, 2026)](https://vice-emu.sourceforge.io/)
- [VICE `NEWS` Changelog (`3.11` `reSID`, `VIC-II`, and `CIA` updates)](https://vice-emu.sourceforge.io/NEWS)
- [VIC-II and FLI Timing (1/3) — C64 OS](https://c64os.com/post/flitiming1)
- [The MOS 6567/6569 Video Interface Controller (VIC-II) Technical Article](https://pc.sux.org/files/vic-article_html_engl_vic_article_1.pdf)
- [MOS Technology 6581 — Wikipedia](https://en.wikipedia.org/wiki/MOS_Technology_6581)
- [MOS Technology 6581 (`6581` vs. `8580` & `reSID`/`reSIDfp`) — VGMPF](https://www.vgmpf.com/Wiki/index.php?title=MOS_Technology_6581)
- [How Sound Chips Work: Inside the YM2149 and the MOS 6581 SID — Soundtracker Museum (Jul 2026)](https://www.soundtracker-museum.com/stories/how_chips_work.php)
- [`drmortalwombat/oscar64` — Optimizing Small-Memory C64 C Compiler (GitHub)](https://github.com/drmortalwombat/oscar64/discussions)
- [Denise C64/Amiga Emulator with PAL Shader & RunAhead — VITNO](https://vitno.org/2023/09/21/denise-c64-amiga-emulator-with-pal-shader-and-runahead/)
