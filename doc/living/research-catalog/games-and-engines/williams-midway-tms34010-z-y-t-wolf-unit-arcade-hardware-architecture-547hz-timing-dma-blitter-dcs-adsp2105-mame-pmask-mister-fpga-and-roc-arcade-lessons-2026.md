# Williams & Midway TMS34010 Arcade Hardware (`Z-Unit`, `Y-Unit`, `T-Unit`, `Wolf Unit`): `54.7 Hz` Timing, Custom DMA Blitter, DCS `ADSP-2105` Audio, MAME `PMASK`, MiSTer & Analogue Pocket FPGA (2024–2026), and Lessons for `roc-arcade`

- **Category**: Games & Engines (Research Library Lane 1)
- **Date**: 2026-12-29
- **Status**: Living Research Reference
- **Program / Tracking**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, `Refs #20785`
- **Related Catalog Articles**:
  - [Capcom CPS-3 Arcade Hardware Architecture](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
  - [Irem M72 and M92 Arcade Hardware Architecture](./irem-m72-and-m92-arcade-hardware-architecture-nec-v30-v33-v35-ga20-ga23-55017hz-vs-60012hz-timing-mister-fpga-and-roc-arcade-lessons-2026.md)
  - [Sega System 16 / 16A / 16B Arcade Hardware](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md)
  - [MAME 0.285–0.289 and FBNeo / Fightcade 2026](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [MiSTer FPGA vs. Software Emulation: Arcade Latency and Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
  - [Arcade Input-to-Photon Latency Budget for `roc-arcade`](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

## 1. Executive Summary

Between 1988 and 1997, Williams Electronics and Midway Games built one of the most distinctive 2D arcade hardware lineages of the era around Texas Instruments' **TMS34010 Graphics System Processor (GSP)**: the **`Z-Unit`**, **`Y-Unit`**, **`T-Unit`**, and **`Wolf Unit`** boards powering _NARC_, _Smash TV_, _Trog_, _Mortal Kombat_, _Mortal Kombat II_, _NBA Jam_, _NBA Jam Tournament Edition_, _Judge Dredd_, _Mortal Kombat 3_, and _WWF WrestleMania_. Unlike contemporary Japanese arcade boards that paired a Motorola 68000 or NEC V30 with fixed-function tilemap and sprite chips (such as [Sega System 16](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md) or [Irem M72/M92](./irem-m72-and-m92-arcade-hardware-architecture-nec-v30-v33-v35-ga20-ga23-55017hz-vs-60012hz-timing-mister-fpga-and-roc-arcade-lessons-2026.md)), the Midway Unit family treated the entire screen as a **bit-addressable linear framebuffer** driven by a single 32-bit programmable graphics CPU plus a custom **DMA blitter** that streamed digitized photography and large scaled sprites directly from ROM into VRAM.

Three architectural traits make this lineage uniquely instructive for `roc-arcade` (`#28437`) and modern deterministic game runtimes:

1. **Severe non-60 Hz display cadence (`54.7 Hz`)**: With an `8 MHz` pixel clock and `400 × 254` visible resolution, Midway `TMS34010` boards run at **`~54.7 Hz`**—nearly `5.3 Hz` below standard `60 Hz` panels, making fixed-60Hz VSync judder immediately visible and forcing explicit Variable Refresh Rate (VRR) or dynamic audio-resampling policies.
2. **Bit-addressable CPU + custom DMA blitter semantics**: Recent FPGA bring-ups (`2024`–`2026`) and MAME updates exposed subtle hardware invariants—including **39+ distinct `TMS34010` move instruction variants**, **`PMASK` plane masking** for pixel reads/writes, DMA negative-dimension underflow protection, and CMOS memory-map interactions—that separate superficial framebuffer rendering from cycle-accurate hardware fidelity.
3. **Audio subsystem leap (`MC6809` CVSD/ADPCM → DCS `ADSP-2105`)**: Moving from `MC6809E @ 2 MHz` + `YM2151` + `OKI M6295` to Midway's **Digital Compression System (DCS)** powered by an **Analog Devices `ADSP-2105` DSP at `10 MHz`** feeding a **`16-bit DAC` at `31.25 kHz`** shows how compressed sample-streaming co-processors replaced FM synthesis for digitized voice and impact-heavy arcade soundscapes.

## 2. The `TMS34010` Graphics System Processor Architecture

Introduced by Texas Instruments in 1986 ([TI TMS34010 / SM34020A Documentation](https://www.alldatasheet.com/html-pdf/463603/TI1/SM34020A/55/1/SM34020A.html); [Ardent Tool 34020/34010 Reference](https://www.ardent-tool.com/video/Unwrapping_34020.html)), the **TMS34010** was the first commercially successful single-chip, fully programmable **32-bit Graphics System Processor (GSP)** with native bit-boundary addressing:

- **Bit-Addressable 4-Gigabit Linear Space**: Instead of byte-aligned pointers, the `TMS34010` addresses memory on **individual bit boundaries** using variable-width data fields (`1` to `32` bits wide) and pixel-oriented addressing modes (`1`, `2`, `4`, `8`, `16` bits per pixel). Both general-purpose game logic and raster graphics operations execute on the same processor.
- **Internal Clock Division (`÷8`)**: External master crystal clocks of **`40 MHz` to `50 MHz`** divide internally by 8, yielding an effective **`5.0 MHz` to `6.25 MHz` instruction clock** ([Midway Unit System Overview](https://en.namu.wiki/w/%EB%AF%B8%EB%93%9C%EC%9B%A8%EC%9D%B4%20%EC%9C%A0%EB%8B%9B%20%EC%8B%9C%EC%8A%A4%ED%85%9C); [Gm0rk T-Unit MiSTer Core](https://github.com/Gm0rk/Arcade-Midway-T-Unit_MiSTer)).
- **Integrated CRT Timing & VRAM Control**: The chip directly generates horizontal/vertical sync timing and manages multiport Video RAM (VRAM) shift registers, removing the need for a separate CRTC ASIC while giving arcade engineers direct software control over visible resolution (`400 × 254` on Midway boards) and frame timing (`54.7 Hz`).
- **Instruction Set Complexity**: Because the ISA combines 32-bit general-purpose instructions, XY-coordinate pixel transfers (`PIXBLT`), window clipping, transparency, and variable-width field moves, hardware and Verilog re-implementations must verify **over 39 distinct move instruction variants** ([Coin-Op Collection Z-Unit/Y-Unit Release Notes](https://www.patreon.com/atrac17/posts/coin-op-presents-115428017)).

## 3. Evolution Across `Z-Unit`, `Y-Unit`, `T-Unit`, and `Wolf Unit`

Williams and Midway iterated on the `TMS34010` platform across four major 2D generations while preserving programmer familiarity and escalating ROM bandwidth, DMA scaling, copy protection, and audio fidelity:

| Board Generation | Era & Flagship Titles                                                                                | Main CPU & Clock                                                   | Video & Custom DMA Blitter                                                                                               | Audio Subsystem                                                                                                                                  | Protection & Hardware Notes                                                                                                                                                                           |
| ---------------- | ---------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`Z-Unit`**     | 1988–1990 (_NARC_)                                                                                   | `TMS34010` (`40–50 MHz` master / `5–6.25 MHz` inst.)               | `400 × 254` visible, `~54.7 Hz`, custom DMA Handler                                                                      | Dual `MC6809` sound boards (`CVSD` / `YM2151` lineage)                                                                                           | Early multi-board stack; established `TMS34010` + DMA blitter pattern ([Coin-Op Collection](https://www.patreon.com/atrac17/posts/coin-op-presents-115428017))                                        |
| **`Y-Unit`**     | 1990–1992 (_Smash TV_, _Trog_, _Super High Impact_, _Mortal Kombat_ rev.)                            | `TMS34010` (`40–50 MHz` master)                                    | `400 × 254` visible, `~54.7 Hz`, DMA Handler (no hardware zoom)                                                          | `CVSD` and `ADPCM` board variants (`MC6809`, `YM2151`, `OKI M6295`)                                                                              | CMOS cheat/config writes can overlap program ROM space if unguarded ([Coin-Op Collection](https://www.patreon.com/atrac17/posts/coin-op-presents-115428017))                                          |
| **`T-Unit`**     | 1993–1994 (_Mortal Kombat_ T-Unit, _Mortal Kombat II_, _NBA Jam_, _NBA Jam TE_, _Judge Dredd_)       | `TMS34010` @ `50 MHz` master (`6.25 MHz` inst.), `512 KB` main RAM | `8 MHz` pixel clock, `400 × 254` visible, `54.7 Hz`; **hardware DMA zoom** added                                         | **ADPCM board** (`MC6809E @ 2 MHz`, `YM2151`, `OKI M6295`, 8-bit DAC) OR **DCS board** (_MK II_: `ADSP-2105 @ 10 MHz`, `16-bit DAC @ 31.25 kHz`) | Per-game security chips on 34010 bus + hidden RAM on ADPCM board ([Gm0rk T-Unit Core](https://github.com/Gm0rk/Arcade-Midway-T-Unit_MiSTer))                                                          |
| **`Wolf Unit`**  | 1994–1997 (_Mortal Kombat 3_, _Ultimate MK3_, _WWF WrestleMania_, _NBA Hangtime_, _2 On 2 Open Ice_) | `TMS34010` @ `50 MHz` master (`6.25 MHz` inst.)                    | `400 × 254` visible, `54.7 Hz`, enhanced DMA blitter with hardware zoom + expanded GFX ROM rows (`16–20×` `8 Mb` EPROMs) | **DCS** (`ADSP-2105 @ 10 MHz`, banked sound ROMs, `16-bit DAC @ 31.25 kHz`)                                                                      | **`PIC16C57`** (`U64`, `625 kHz`) security microcontroller providing game ID code & serial number ([MAME `midwunit.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/williams/midwunit.cpp)) |

### Why Midway Kept the `TMS34010` + Custom DMA Blitter for Nearly a Decade

Rather than switching to hardware tilemap layers, Midway's art pipeline relied on **digitized live-action actors and large pre-rendered bitmaps** (_Mortal Kombat_, _NBA Jam_). Fixed-size `8 × 8` or `16 × 16` tile-based sprite engines suffered from scanline sprite-count limits and palette-slot fragmentation when displaying full-screen digitized fighters. By pairing a general-purpose `TMS34010` with a **custom DMA blitter** (which offloaded rectangular ROM-to-VRAM copies, constant-color fills, transparency skipping, and—starting with `T-Unit`—fractional **hardware zoom**), Midway could composite arbitrary-size digitized frames directly into VRAM while keeping the CPU free for game state, AI, and collision logic.

## 4. Deep Dive: Emulation & FPGA Edge Cases (`2024`–`2026`)

### 4.1 MAME `TMS34010` `PMASK` Plane Masking

Recent MAME development in `src/devices/cpu/tms34010/tms34010.cpp` implemented **`PMASK` plane masking** for `TMS34010` pixel reads and writes ([MAMEInfo / `tms34010.cpp` Changelog](https://mashinfo.github.io/mameinfo/)). On real silicon, `PMASK` preserves protected bit planes during pixel writes by blending destination bits back during raster operations and partial-pixel writes, while leaving ordinary non-pixel data accesses and `TMS34020` masking semantics unchanged. Omitting `PMASK` causes subtle palette-index corruption and shadow/highlight glitches in games that pack overlay or priority flags into upper pixel bits.

### 4.2 Custom DMA Blitter & CPU Verification Bugs in FPGA Cores

Bringing Midway Unit boards to cycle-accurate FPGA hardware uncovered edge cases that high-level emulators often paper over:

- **DMA Negative-Dimension Underflow**: In the Coin-Op Collection `Z-Unit` (RC2) and `Y-Unit` (RC3) FPGA builds ([Coin-Op Collection Nov 2024 Notes](https://www.patreon.com/atrac17/posts/coin-op-presents-115428017)), unguarded DMA width/height registers could underflow into negative dimensions during clipped sprite blits, hanging or corrupting VRAM unless explicit negative-dimension protection matched original PAL/ASIC behavior.
- **39+ Move Instruction Variants**: Subtle flag and sign-extension bugs across the `TMS34010`'s 39+ move-field variants broke gameplay state or physics in titles like _Trog_ and _Super High Impact_ until verified instruction-by-instruction against MAME and real hardware.
- **CMOS Overwrite Hazards**: Misrouted CMOS cheat/configuration writes addressed by the `TMS34010` could clobber program memory or ROM space on FPGA memory maps without strict write-enable gating.
- **Security Microcontrollers (`PIC16C57`) & Hidden RAM**: `T-Unit` boards combine per-game security chips on the `TMS34010` bus with hidden RAM on the ADPCM audio board ([Gm0rk T-Unit Core](https://github.com/Gm0rk/Arcade-Midway-T-Unit_MiSTer)), while `Wolf Unit` enforces game ID and serial-number handshakes via a **`Microchip PIC16C57`** (`U64`) clocked at `625 kHz` ([MAME `midwunit.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/williams/midwunit.cpp)).

### 4.3 2025–2026 MiSTer FPGA & Analogue Pocket Ecosystem Status

The FPGA preservation landscape for Midway `TMS34010` hardware matured rapidly between late 2024 and December 2026:

- **Coin-Op Collection (`atrac17`)**: Shipped `Z-Unit` (RC2) and `Y-Unit` (RC3, CVSD & ADPCM variants) for MiSTer FPGA in November 2024 ([Coin-Op Collection RC Notes](https://www.patreon.com/atrac17/posts/coin-op-presents-115428017)), and outlined its 2025 roadmap covering `T-Unit` (ADPCM and DCS) and `Wolf Unit` (_Mortal Kombat 3_, _WWF WrestleMania_) ([Coin-Op 2025 Roadmap](https://www.patreon.com/atrac17/posts/coin-op-2025-115560631)).
- **Open-Source MiSTer `T-Unit` Core (`Gm0rk/Arcade-Midway-T-Unit_MiSTer`)**: Published under **GPL-3.0-or-later** (with `ADSP-2105` and DCS board RTL derived from MAME under BSD-3-Clause, reusing `mc6809`, jotego's `jt51`/`jt6295`, and Sorgelig's MiSTer SDRAM framework), implementing `TMS34010 @ 50 MHz`, `400 × 254 @ 54.7 Hz`, both ADPCM and DCS sound boards, and per-game bus security for _Mortal Kombat_ (T-Unit), _Mortal Kombat II_, _NBA Jam_, _NBA Jam TE_, and _Judge Dredd_ ([GitHub Repository](https://github.com/Gm0rk/Arcade-Midway-T-Unit_MiSTer)).
- **Analogue Pocket `openFPGA` Port (`EmDav.MK2`, Dec 4, 2026)**: On **December 4, 2026**, EmDav released **`EmDav.MK2` v0.1.0** for Analogue Pocket—bringing _Mortal Kombat II_ (`TMS34010`, DMA blitter, DCS `ADSP-2105` audio) to handheld FPGA hardware using board RTL derived from Gm0rk's Wolf Unit MiSTer core ([openFPGA Library Release](https://openfpga-library.github.io/analogue-pocket/arcade/mortal%20kombat%20ii/2026/12/04/emdav-mk2.html)).

## 5. Audio Evolution: `MC6809` ADPCM to Midway DCS (`ADSP-2105`)

Midway's mid-generation switch on `T-Unit` (_Mortal Kombat II_) from the legacy `MC6809E` sound board to **DCS (Digital Compression System)** represents a clean architectural inflection point:

- **Legacy ADPCM Board (`Y-Unit` / early `T-Unit`)**: Driven by an `MC6809E @ 2 MHz` coordinating a Yamaha `YM2151` FM synthesizer (`YM3012` DAC), an `OKI M6295` 4-channel ADPCM chip, and an 8-bit DAC. Music relied on FM synthesis while speech and hits were constrained by 4-bit ADPCM sample rates and channel counts.
- **Midway DCS Board (_Mortal Kombat II_, `Wolf Unit`)**: Replaced the entire FM + ADPCM stack with a programmable **Analog Devices `ADSP-2105` 16-bit fixed-point DSP running at `10 MHz`**, banked sound ROMs, and a **`16-bit DAC` outputting at `31.25 kHz`** ([Gm0rk T-Unit Core](https://github.com/Gm0rk/Arcade-Midway-T-Unit_MiSTer); [Midway Unit System Overview](https://en.namu.wiki/w/%EB%AF%B8%EB%93%9C%EC%9B%A8%EC%9D%B4%20%EC%9C%A0%EB%8B%9B%20%EC%8B%9C%EC%8A%A4%ED%85%9C)). Software codecs running on the DSP decompressed high-ratio audio streams on the fly, delivering crisp digitized voice, multi-track sampled music, and layered fighting-game sound effects without discrete synth chips.

## 6. Concrete Architectural Lessons for `roc-arcade` (`#28437`)

1. **First-Class Non-60 Hz Simulation & VRR Pacing (`54.7 Hz` Stress Test)**:
   - Unlike Capcom CPS-3 (`59.599 Hz`) or Neo Geo (`59.185 Hz`), Midway's **`54.7 Hz`** cadence differs from `60 Hz` by nearly **9%**. Any `roc-arcade` host shell that hardcodes `16.667 ms` frame pacing or locks simulation steps to display VSync will either run games ~9.7% too fast or introduce rhythmic frame-duplication judder every ~11 frames.
   - **Design rule for `roc-arcade`**: Keep the core simulation tick strictly decoupled from host presentation via an explicit rational frame-rate descriptor (e.g., `54.7068 Hz` or exact `pixel_clock / (htotal * vtotal)`), pair it with VRR (`Adaptive-Sync` / `FreeSync` / `G-Sync`) when available, and apply small-ratio dynamic audio resampling (`±0.5%`–`1%` when locking to `60 Hz` or `120 Hz` fixed panels, or fractional frame-pacing with low-latency audio ring buffers) as analyzed in [Arcade Input-to-Photon Latency Budget](./arcade-input-to-photon-latency-budget-for-roc-arcade.md).
2. **Blitter Command Lists vs. Fixed Tilemaps in Pure Functional Game Code**:
   - Midway's DMA blitter model maps surprisingly well to **Roc's pure-functional host/app boundary**: the Roc game app can emit a flat, immutable **blit command list** (source atlas rect, destination XY, fractional scale/zoom, palette index, plane mask, flip flags) per frame, while the native/Wasm host executes GPU instanced quads or software blits in a single pass.
   - Guard against **negative-dimension and zero-size rect underflow** at the command-list boundary (mirroring the `Z-Unit`/`Y-Unit` DMA hardware bug) by validating unsigned dimensions (`U32`) and clipping rects deterministically before submission.
3. **Plane-Masking (`PMASK`) & Palette-Indexed Effects**:
   - For retro-styled `roc-arcade` titles that emulate digitized-sprite shadows, hit-flashes, or palette-swap fighters (_Mortal Kombat_ ninja swaps), supporting an explicit **palette-index / plane-mask bitfield** in the sprite shader avoids duplicating textures in memory across Android, desktop, and WebAssembly targets.
4. **Decoupled Streaming Audio Mixer (`31.25 kHz` DCS Pattern)**:
   - Midway's shift to DCS (`ADSP-2105`) demonstrates why arcade audio should run as an **isolated, deterministic sample-rate mixer** decoupled from video refresh. In `roc-arcade`, emitting timestamped sound triggers from the simulation step into a fixed-rate audio thread (`48 kHz` host output with integer-ratio or high-quality sinc resampling for retro `31.25 kHz` / `22.05 kHz` assets) guarantees glitch-free audio even when frame timing varies across `54.7 Hz`, `55.017 Hz` (Irem M72), and `60 Hz`.
5. **Cross-Platform Determinism (Desktop, Android, Wasm, GGPO Rollback)**:
   - Because `TMS34010` games use integer XY coordinates, fixed-point DMA zoom factors, and deterministic single-CPU state, they are ideal reference models for `roc-arcade` rollback netplay ([MAME / FBNeo / Fightcade GGPO Reference](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)): keep all gameplay coordinates, hitboxes, and zoom factors in deterministic fixed-point integers so state snapshots remain compact and bit-identical across ARM64 Android, x86_64 Linux/Windows, and `wasm32`.

## 7. Primary Sources & References

- [Gm0rk/Arcade-Midway-T-Unit_MiSTer — GitHub](https://github.com/Gm0rk/Arcade-Midway-T-Unit_MiSTer) (`TMS34010 @ 50 MHz`, `8 MHz` pixel clock, `400 × 254 @ 54.7 Hz`, ADPCM vs. DCS `ADSP-2105 @ 10 MHz` / `31.25 kHz` 16-bit DAC, GPL-3.0-or-later / BSD-3-Clause)
- [EmDav.MK2 v0.1.0 for Analogue Pocket — openFPGA Library (Dec 4, 2026)](https://openfpga-library.github.io/analogue-pocket/arcade/mortal%20kombat%20ii/2026/12/04/emdav-mk2.html)
- [Coin-Op Collection `Z-Unit` (RC2) & `Y-Unit` (RC3) FPGA Release Notes (Nov 8, 2024)](https://www.patreon.com/atrac17/posts/coin-op-presents-115428017)
- [Coin-Op Collection 2025 Roadmap (`T-Unit` & `Wolf Unit`)](https://www.patreon.com/atrac17/posts/coin-op-2025-115560631)
- [MAME `midwunit.cpp` Midway Wolf-Unit Driver — GitHub](https://github.com/mamedev/mame/blob/master/src/mame/williams/midwunit.cpp)
- [MAMEInfo `tms34010.cpp` `PMASK` Plane Masking Changelog](https://mashinfo.github.io/mameinfo/)
- [Texas Instruments `SM34020A` / `TMS34010` Datasheet Reference](https://www.alldatasheet.com/html-pdf/463603/TI1/SM34020A/55/1/SM34020A.html)
- [Midway Unit System Hardware Overview — NamuWiki](https://en.namu.wiki/w/%EB%AF%B8%EB%93%9C%EC%9B%A8%EC%9D%B4%20%EC%9C%A0%EB%8B%9B%20%EC%8B%9C%EC%8A%A4%ED%85%9C)

## 8. Queued Follow-Up Topics for Lane 1

- **Sega Super Scaler (`Hang-On`, `Space Harrier`, `OutRun`, `After Burner` / `X-Board` & `Y-Board`) and `CannonBall` Engine**: Dual `68000` + hardware sprite-scaling road/object pipelines, `60 Hz` vs. `30 Hz` frame-doubling, and open-source C++ re-implementation lessons for `roc-arcade` pseudo-3D racers.
- **Konami `System GX` (`K053247` / `K056832` / `K054539`)**: 32-bit `68EC020` + multi-layer ROZ/alpha-blending hardware, `59.17 Hz` timing, and modern MAME/FPGA preservation status.
