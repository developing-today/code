# Namco System 1 Arcade Hardware Architecture (1987–1992): Triple MC6809E, CUS117 MMU, YM2151 + CUS30 Audio, `60.606061 Hz` Mirror-Cabinet Flip Geometry, Jotego `jtshouse` FPGA Core, and ROC Arcade Catalog (`#28437`) Lessons

- **Catalog lane**: Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Tracking issues**: Refs #20785, Refs #28437
- **Last verified**: 2026-12-29
- **Primary targets**: ROC Arcade Catalog (`#28437`, `doc/roc-arcade-program/`), modular arcade cabinet orientation/flip metadata, hybrid FM + wavetable synth contracts, and deterministic `60.606 Hz` frame pacing

## 1. Executive Summary

**Namco System 1** (1987–1992) was Namco's standardized, kit-swappable 8-bit/16-bit-era arcade platform—succeeding System 86 and powering _Galaga '88_, _Dragon Spirit_, _Pac-Mania_, _Splatterhouse_, _Yokai Dochuki_, _Marchen Maze_, _Berabowman_, _Bakutotsu Kijuutei_, _Rompers_, and _World Court_ ([MAME `namcos1.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/namco/namcos1.cpp), [MAME `0.289` `galaga88`](https://data.spludlow.co.uk/mame/machine/galaga88), [MAME `0.289` `dspirit`](https://data.spludlow.co.uk/mame/machine/dspirit)).

Rather than moving immediately to a 16-bit Motorola 68000 (which Namco reserved for System 2), System 1 squeezed extraordinary mileage out of **three Motorola MC6809E CPUs (`1.536 MHz`)** plus a **Hitachi HD63701 MCU**, mediated by the **CUS117** custom MMU, **per-game Key Custom protection ICs**, a **hybrid triple-source audio subsystem** (**Yamaha YM2151 OPM** + **Namco CUS30 8-channel wavetable** + **stereo 8-bit R-2R DACs**), and **`288×224` @ `60.606061 Hz`** video. Its physical cabinet conventions—especially **180°-inverted mirror-projected horizontal cabinets**—created real preservation edge cases in modern FPGA cores like Jotego's **`jtshouse`** ([`jotego/jtcores#767`](https://github.com/jotego/jtcores/issues/767)).

## 2. Hardware Architecture Specification

| Subsystem                   | Verified Specification                                                                                       | Notes & Preservation Significance                                                                                             |
| --------------------------- | ------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- |
| **Main / Sub / Sound CPUs** | **3× Motorola MC6809E** @ `1.536 MHz`                                                                        | Main + Sub CPUs share banked address space via **CUS117 MMU**; third 6809E drives audio                                       |
| **I/O & Support MCU**       | **Hitachi HD63701V0** (`6.144 MHz` ext / `1.536 MHz` E-clock)                                                | Handles coin/control inputs, watchdog, and audio/system coordination                                                          |
| **Memory Mapping**          | **Namco CUS117** custom MMU                                                                                  | Maps shared ROM/RAM banks cleanly across Main and Sub 6809E buses (rewritten in MAME for cycle/banking accuracy)              |
| **Anti-Bootleg Protection** | **Per-game Key Custom IC** (unique per game family)                                                          | Maps game-specific address/data scrambling and RNG/ID registers on the kit ROM board                                          |
| **Audio Stack**             | **YM2151 OPM** (`3.579545 MHz`) + **Namco CUS30** (8-ch stereo wavetable @ `12 kHz`) + **2× 8-bit R-2R DAC** | Layers crisp 4-op FM percussion/leads over classic Namco wavetable bass/chords and PCM voice clips                            |
| **Video Resolution & Rate** | **`288×224`** @ **`60.606061 Hz`** (15 kHz CRT)                                                              | Supports both horizontal (0° / 180° flipped) and vertical/TATE (90° / 270°, e.g., _Galaga '88_, _Dragon Spirit_, _Pac-Mania_) |
| **ROM Kit Architecture**    | Standardized mainboard + swappable ROM/Key Custom sub-board                                                  | Early Japanese kit-conversion model reducing operator hardware cost across 30+ titles                                         |

Sources: [MAME `0.289` `galaga88`](https://data.spludlow.co.uk/mame/machine/galaga88), [Arcade Database `bakutotu`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=bakutotu), [Arcade Database `berabohmb`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=berabohmb&lang=en), [PixelatedArcade `pac-mania`](https://www.pixelatedarcade.com/games/pac-mania/techspecs), and [MAME `namcos1.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/namco/namcos1.cpp).

## 3. Preservation Edge Cases & Modern FPGA Cores (Jotego `jtshouse`)

### 3.1 The Mirror-Cabinet 180° Flip & NVRAM Gotcha

- A notable real-world preservation surprise surfaced in Jotego's MiSTer FPGA & Analogue Pocket **`jtshouse`** core ([`jotego/jtcores#767`](https://github.com/jotego/jtcores/issues/767), closed Jan 10, 2025; Namco System 1 milestone **20/20 issues closed**, [`jotego/jtcores` Milestones](https://github.com/jotego/jtcores/milestones)):
  - Many horizontal Namco System 1 cabinets (including _Splatterhouse_, _World Court_, _Bakutotsu Kijuutei_, and _Berabowman_) physically displayed the CRT **through an angled cabinet mirror**, meaning the PCB's **default hardware output is 180° upside-down** unless the operator toggles the flip setting inside the service menu and persists it to NVRAM.
  - On analog 15 kHz CRT outputs (e.g., MiSTerCade in a vertical Astro City), post-processing rotation is unavailable without adding frame-buffer lag (`vscale_mode` HDMI scaler adds +1 frame of latency; [`r/MiSTerFPGA`](https://www.reddit.com/r/MiSTerFPGA/comments/1e3v8hb/namco_system_1_rotate/)). Therefore, authentic FPGA preservation requires **default pre-seeded NVRAM blobs** inside `.mra` manifests for games whose factory defaults assume mirrored cabinets.

### 3.2 Asymmetric Multi-CPU Synchronization & Key Custom Decapping

- Coordinating three 6809E CPUs plus an HD63701 MCU across shared CUS117-banked memory exposes subtle lockup bugs when bus timing or IRQ handshakes drift (e.g., MCU lockups tracked during `jtshouse` bring-up in [`jotego/jtcores#410`](https://github.com/jotego/jtcores/issues/410)).
- Per-game Key Custom ICs meant that supporting the System 1 mainboard once was not enough—each title family required mapping its specific Key Custom register behavior without relying on volatile suicide batteries (giving System 1 PCBs far better physical survival rates than Capcom CPS-2/CPS-3).

## 4. Concrete Relevance & Lessons for ROC Arcade Catalog (`#28437`)

1. **First-class display orientation & flip metadata (`0°`, `90°`, `180°`, `270°`, `mirror_x`, `mirror_y`)**: Namco System 1's mirror-cabinet default proves that **display orientation and flip state belong in declarative catalog metadata**, separate from game logic and NVRAM defaults. In `doc/roc-arcade-program/`, every catalog entry should declare `native_orientation` (`Horizontal` | `Vertical270` | `Vertical90`) and `logical_resolution` (`288×224`, `320×240`, etc.) so Wasm, Android portrait/landscape, and rotated arcade cabinets apply zero-latency transform matrices cleanly.
2. **Pre-seeded default NVRAM / DIP profiles**: Just as MiSTer `.mra` files need explicit default NVRAM blocks so games boot playable without diving into service menus, ROC Arcade Catalog games should define typed, deterministic default `CabinetConfig` records (difficulty, lives, free-play, screen-flip) stored as pure data alongside the game manifest.
3. **Hybrid audio mixer abstraction (FM + wavetable + PCM)**: System 1's memorable soundtracks (_Splatterhouse_, _Dragon Spirit_, _Galaga '88_) came from pairing FM synthesis (`YM2151`) with 8-channel wavetable (`CUS30`) and stereo 8-bit PCM. Exposing a lightweight multi-bus synth/PCM mixer contract in the ROC Arcade audio host lets pure Roc games achieve rich retro audio with tiny asset footprints (kilobytes of waveforms instead of megabytes of streamed MP3/OGG).
4. **Kit-swappable platform contract**: System 1's economic success came from keeping the mainboard + CUS117 + audio stack fixed across 30+ diverse genres (vertical shmups, isometric mazes, horror beat-'em-ups, sports). The ROC Arcade Catalog (`#28437`) mirrors this exact strategy: one stable, minimal host ABI powering dozens of genre-diverse pure Roc games.

## 5. Related Catalog Articles

- [Capcom CPS-3 Arcade Hardware Architecture: SH-2, SIMM Suicide Decryption, `59.599 Hz` Timing, Jotego `jtcps3` MiSTer FPGA, and ROC Arcade Lessons](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
- [Cave CV1000 SH-3 Danmaku Arcade Hardware: EP1C12 FPGA Blitter, CPU Slowdown, `60.018 Hz` Timing, NAND Bad Blocks, and ROC Arcade Lessons](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)
- [Neo Geo MVS/AES and Capcom CPS-1/CPS-2 Arcade Hardware Architecture](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
- [Neo Geo Fix Layer and CPS Sprite Budget Contracts for ROC Arcade](./neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade.md)
- [MiSTer FPGA vs. Software Emulation: Arcade Latency and Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
- [PSn00bSDK PlayStation 1 Homebrew SDK and PSX Arcade Boards (System 573, Namco System 11/12) for ROC Arcade](./psn00bsdk-playstation-1-homebrew-sdk-fixed-point-gte-unified-vram-dynamic-linker-and-psx-arcade-boards-system-573-namco-11-12-for-roc-arcade-2026.md)
- [ScummVM MetaEngine Detection and Event Recorder Patterns for ROC Arcade Catalog](./scummvm-metaengine-detection-and-event-recorder-patterns-for-roc-arcade-catalog-2026.md)

## 6. Primary Sources

- MAME `namcos1.cpp` source — [github.com/mamedev/mame/blob/master/src/mame/namco/namcos1.cpp](https://github.com/mamedev/mame/blob/master/src/mame/namco/namcos1.cpp)
- MAME `0.289` Namco System 1 machine specs — [`galaga88`](https://data.spludlow.co.uk/mame/machine/galaga88) and [`dspirit`](https://data.spludlow.co.uk/mame/machine/dspirit)
- Arcade Database MAME entries (`288×224 @ 60.606061 Hz`, 180° flip) — [`bakutotu`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=bakutotu) and [`berabohmb`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=berabohmb&lang=en)
- PixelatedArcade — [Pac-Mania Technical Specs](https://www.pixelatedarcade.com/games/pac-mania/techspecs)
- Jotego `jtcores` Namco System 1 (`jtshouse`) FPGA milestone & mirror-flip NVRAM analysis — [Milestones](https://github.com/jotego/jtcores/milestones), [Issue `#767` (`shouse: flip not working`)](https://github.com/jotego/jtcores/issues/767), and [Issue `#410` (`shouse: MCU lock up`)](https://github.com/jotego/jtcores/issues/410)
- `r/MiSTerFPGA` — [Namco System 1 rotation & analog CRT vs. HDMI scaler lag](https://www.reddit.com/r/MiSTerFPGA/comments/1e3v8hb/namco_system_1_rotate/)
