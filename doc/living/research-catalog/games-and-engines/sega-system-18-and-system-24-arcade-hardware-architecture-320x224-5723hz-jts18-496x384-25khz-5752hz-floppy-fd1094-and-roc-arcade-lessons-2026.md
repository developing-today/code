# Sega System 18 (`320×224 @ 57.23 Hz`, `JTS18`) & Sega System 24 (`496×384 @ 57.52416 Hz`, 25 kHz CRT, Floppy Media): FD1094 Suicide CPUs, Sub-60 Hz Timing & Preservation Lessons for ROC Arcade

- **Catalog lane**: Games & Engines (Lane 1)
- **Batch**: `research-library-lane1-b206-v1`
- **Status**: `r2` deep-dive reference (verified against MAME Arcade Database `segas18.cpp` / `segas24.cpp` technical specs and Jotego `JTS18` MiSTer FPGA documentation as of December 2026)
- **Scope**: **Sega System 18 (1989–1992)** and **Sega System 24 (1988–1994)** — bridging [Sega System 16 / 16A / 16B](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md) and [Sega System 32 / Multi 32](./sega-system-32-and-multi-32-arcade-hardware-architecture-nec-v60-32bit-cpu-ym3438-rf5c68-audio-sprite-scaling-and-roc-arcade-lessons-2026.md), alongside [Sega Super Scaler](./sega-super-scaler-outrun-x-board-y-board-arcade-hardware-dual-triple-68000-road-sprite-asics-segapcm-cannonball-jtoutrun-fpga-and-roc-arcade-lessons-2026.md) and [Jotego `jtcores`](./jotego-jtcores-1250-titles-jtsim-scenes-and-kicad-pcb-preservation-2026.md) for **ROC Arcade (`#28437`)**.

---

## 1. Executive Summary & Architectural Verdict

Between Sega's workhorse **System 16** (1985) and its 32-bit **System 32** (1990), Sega deployed two transitional 68000-era arcade platforms with sharply different display and media bets:

- **Sega System 18 (1989–1992, `sega/segas18.cpp`)**: Evolved System 16's 15 kHz standard-resolution **`320×224 @ 57.23 Hz`** pipeline while upgrading audio to **YM3438 + Ricoh RF5C68 PCM** (the exact sound lineage later carried into System 32) and adding Mega Drive-compatible VDP layering—powering _Shadow Dancer_ (1989) and _Alien Storm_ (1990), and preserved in hardware-accurate FPGA via **Jotego's `JTS18`** MiSTer core ([Arcade Database `shdancer`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=shdancer); [Sega Arcade Hardware Overview, Apr 2026](https://syltefar.com/entry/?id=18024)).
- **Sega System 24 (1988–1994, `sega/segas24.cpp`)**: Targeted crisp **medium-resolution 25 kHz CRTs** at **`496×384 @ 57.52416 Hz`** (both horizontal and **270°-rotated vertical** cabinets), paired with **3.5" floppy-disk media** and **YM2151 OPM + 8-bit R-2R DAC** audio—powering _Hot Rod_, _Gain Ground_, _Crack Down_, _Bonanza Bros_, and _Scramble Spirits_ ([Arcade Database `hotrod`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=hotrod&arcade_only=0&autosearch=1&lang=en); [`gground`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=gground); [`crkdownj`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=crkdownj&search_id=)).

For **ROC Arcade (`#28437`)**:

1. **Treat sub-60 Hz refresh rates (`57.23 Hz` and `57.52416 Hz`) as first-class host timing contracts**: Both platforms run ~2.5–2.8 Hz below 60 Hz; hard-coding 60 Hz causes visible frame-pacing judder or ~4.6% audio pitch drift unless the host supports **VRR/FreeSync** or dynamic audio rate control.
2. **Support arbitrary non-15 kHz logical resolutions (`496×384`) and 270° cabinet rotation** natively in the ROC Arcade display contract so crisp medium-res arcade games don't get crushed into 240p assumptions.
3. **Never tie swappable game media to volatile per-board keys**: System 24 proved the operational appeal of swappable floppy cartridges on a shared motherboard, while its **FD1094 battery-backed suicide CPUs** (`317-0058-*`, also used across System 18 `317-0146`/`0147`/`0148`/`0154`) demonstrated how volatile decryption keys destroy long-term preservation.

---

## 2. Architecture Comparison: System 16B vs. System 18 vs. System 24 vs. System 32

| Dimension                   | Sega System 16B (1987)                   | Sega System 18 (1989)                                                           | Sega System 24 (1988)                                               | Sega System 32 (1990)                          |
| :-------------------------- | :--------------------------------------- | :------------------------------------------------------------------------------ | :------------------------------------------------------------------ | :--------------------------------------------- |
| **MAME Driver**             | `segas16b.cpp`                           | `sega/segas18.cpp`                                                              | `sega/segas24.cpp`                                                  | `segas32.cpp`                                  |
| **Video Resolution & Rate** | `320×224` @ `60 Hz` (15 kHz)             | **`320×224 @ 57.23 Hz`** (15 kHz CRT)                                           | **`496×384 @ 57.52416 Hz`** (**25 kHz** medium-res CRT; H & 270° V) | `320×224` @ `60 Hz` (15 kHz)                   |
| **Audio Subsystem**         | `YM2151` + `uPD7759`                     | `YM3438` + `RF5C68` PCM                                                         | **`YM2151 OPM` + 8-Bit R-2R DAC**                                   | Dual `YM3438` + `RF5C68` PCM                   |
| **Media & DRM**             | Mask ROM + FD1089/FD1094                 | Mask ROM + **FD1094** (`317-0146`–`0154`)                                       | **3.5" Floppy Disk** + **FD1094** (`317-0058-*`)                    | Mask ROM + custom encryption                   |
| **Flagship Titles**         | _Shinobi_, _Golden Axe_, _Altered Beast_ | _Shadow Dancer_, _Alien Storm_, _Moonwalker_                                    | _Hot Rod_, _Gain Ground_, _Crack Down_, _Bonanza Bros_              | _OutRunners_, _Golden Axe: RODA_, _Rad Mobile_ |
| **MiSTer FPGA Core**        | Jotego `JTS16`                           | **Jotego `JTS18`** ([Syltefar, Apr 2026](https://syltefar.com/entry/?id=18024)) | Software emulation (MAME `segas24.cpp`)                             | Software emulation                             |

---

## 3. Preservation Failure Modes & Design Trade-Offs

- **Sub-60 Hz Frame Pacing & Audio Slip**: At `57.23 Hz` (System 18) and `57.52416 Hz` (System 24), fixed 60 Hz LCDs drop or duplicate a frame every ~0.36–0.40 seconds unless VRR (`gamescope`/Wayland/Vulkan) is active or the emulator runs dynamic audio resampling.
- **25 kHz Medium-Resolution Scaling**: System 24's `496×384` progressive framebuffer offers ~2.6× the pixel count of `320×224`, enabling readable 3-player tactical layouts (_Gain Ground_) and split-screen play (_Bonanza Bros_, _Crack Down_)—but requires integer-safe scaling or high-DPI CRT shaders on 1080p/4K displays (`384 × 5 = 1920`, `384 × 2 = 768`).
- **FD1094 Battery-Backed Suicide Keys + Magnetic Media Rot**: System 24 combined two separate physical decay vectors—magnetic floppy degradation and battery-backed SRAM key loss inside the Hitachi FD1094 CPU—requiring community key-table reconstruction and decrypted ROM conversions to keep hardware playable ([Arcade Database `astorm`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=astorm)).

---

## 4. Sources & References

1. [Arcade Database (MAME) — `shdancer` (`sega/segas18.cpp`, Shadow Dancer)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=shdancer) — Verified System 18 `320×224 @ 57.23 Hz`, 15 kHz CRT, 1989.
2. [Arcade Database (MAME) — `astorm` (`sega/segas18.cpp`, Alien Storm)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=astorm) — Verified System 18 FD1094 (`317-0154` / `317-0146`–`0148`) encryption sets and `320×224 @ 57.23 Hz` timing.
3. [Arcade Database (MAME) — `hotrod` (`sega/segas24.cpp`, Hot Rod)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=hotrod&arcade_only=0&autosearch=1&lang=en) — Verified System 24 floppy-based architecture and `496×384 @ 57.52416 Hz`, CRT 25 kHz.
4. [Arcade Database (MAME) — `gground` (`sega/segas24.cpp`, Gain Ground)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=gground) — Verified System 24 FD1094 (`317-0058-03d`), 3-player support, and 270°-rotated `496×384 @ 57.52416 Hz` display.
5. [Arcade Database (MAME) — `crkdownj` (`sega/segas24.cpp`, Crack Down)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=crkdownj&search_id=) — Verified System 24 `YM2151 OPM` + 8-Bit R-2R DAC audio subsystem.
6. [Syltefar — Sega Arcade Hardware Overview (Apr 24, 2026)](https://syltefar.com/entry/?id=18024) — Verified Jotego `JTS18` MiSTer FPGA core coverage for Sega System 18.

### Related Sibling Catalog References

- [Sega System 16 / 16A / 16B: 68000, YM2151, FD1089/FD1094 & Jotego `JTS16`](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md)
- [Sega System 32 & Multi 32: NEC V60, YM3438, RF5C68 & Sprite Scaling](./sega-system-32-and-multi-32-arcade-hardware-architecture-nec-v60-32bit-cpu-ym3438-rf5c68-audio-sprite-scaling-and-roc-arcade-lessons-2026.md)
- [Sega Super Scaler (OutRun, X-Board, Y-Board): Road/Sprite ASICs & `jtoutrun`](./sega-super-scaler-outrun-x-board-y-board-arcade-hardware-dual-triple-68000-road-sprite-asics-segapcm-cannonball-jtoutrun-fpga-and-roc-arcade-lessons-2026.md)
- [Jotego `jtcores`: 1,250+ Titles, `jtsim` Scenes & KiCad PCB Preservation](./jotego-jtcores-1250-titles-jtsim-scenes-and-kicad-pcb-preservation-2026.md)
