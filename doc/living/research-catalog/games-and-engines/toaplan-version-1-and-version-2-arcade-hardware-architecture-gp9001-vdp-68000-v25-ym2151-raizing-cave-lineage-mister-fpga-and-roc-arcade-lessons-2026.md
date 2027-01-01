# Toaplan Version 1 & Version 2 Arcade Hardware Architecture (`1988`–`1994`): `GP9001` VDP, Dual-VDP Danmaku Mixing, `68000` + `V25`/`HD647180` Fragmentation, `59.637 Hz` TATE Timing, MiSTer/OpenFPGA Preservation (`2024`–`2026`), and ROC Arcade (`#28437`) Lessons

- **Category:** `games-and-engines` (Research Library Lane 1)
- **Status:** Researched (`2026-12-29`)
- **Next Refresh:** `2027-03-29` (track Coin-Op Collection K3 dual-`GP9001` _Batsugun_/_Dogyuun_/_V-V_ MiSTer & OpenFPGA releases and MAME `gp9001.cpp` priority updates)
- **Program Relevance:** **ROC Arcade Catalog (`#28437`)**, `doc/roc-arcade-program/`, vertical TATE shmup/danmaku design, deterministic audio re-triggering, and input-to-photon latency budgets
- **Related Catalog Articles:**
  - [Cave CV1000 SH-3 Danmaku Arcade Hardware (`EP1C12` FPGA Blitter, `60.018 Hz` Timing)](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)
  - [Capcom CPS-3 Arcade Hardware Architecture (`59.599 Hz` Timing, `JTCPS3` MiSTer FPGA)](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
  - [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
  - [Batocera Linux v43 to v44 Cabinet Appliance Architecture](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
  - [BizHawk 2.10 to 2.11.1 Determinism & TAS Automation](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md)
  - [Atari 2600 6507/TIA Racing the Beam & Homebrew Lessons](./atari-2600-6507-tia-racing-the-beam-128-byte-ram-stella-7-emulator-and-dasm-batari-basic-homebrew-lessons-for-roc-arcade-2026.md)
  - [Butano Modern C++20 GBA Homebrew Engine (Zero-Heap Pools & Fixed-Point)](./butano-modern-cpp20-gba-homebrew-engine-zero-heap-pools-fixed-point-hdma-and-mgba-workflow-for-roc-arcade-2026.md)

## 1. Executive Summary

Toaplan's **Version 1 (`TP-012`–`TP-019`, 1988–1990)** and **Version 2 (`TP-020`–`TP-033`, 1991–1994)** arcade boards forged the architectural bridge between classic 16-bit scrolling shooters (_Truxton_, _Zero Wing_, _Hellfire_, _Fire Shark_) and modern _danmaku_ (bullet-hell) shooters (_Truxton II_, _Dogyuun_, _V-V / Grind Stormer_, and _Batsugun_). After Toaplan's 1994 bankruptcy, its hardware and engineering alumni directly seeded **Eighting / Raizing** (which continued shipping `GP9001`-based boards such as _Mahou Daisakusen_, _Shippu Mahou Daisakusen_, and _Battle Garegga_) and **Cave** (which evolved the _Batsugun_ blueprint into `68000` and `CV1000` danmaku platforms).

What makes Toaplan V1/V2 uniquely instructive for modern preservation and for **ROC Arcade (`#28437`)** is the contrast between its clean **visual core** (the custom `GP9001` VDP—doubled on late V2 boards for dense layer/bullet mixing at **`320×240 @ 59.637405 Hz`**, `270°` vertical TATE) and its **wildly fragmented per-PCB audio/MCU subsystems** (Z80, `TMS320C10` DSP, `HD647180`/Z180, `NEC V25`, or direct 68000-to-`OKI MSM6295` register writes with no sound CPU at all). Active `2024`–`2026` FPGA preservation work by **Coin-Op Collection** (`atrac17` & Pramod) and **MAME `gp9001.cpp`** updates (`#14949`) expose concrete pitfalls around SDRAM-induced frame lag, ADPCM command re-triggering, and hardware timer calibration.

## 2. Hardware Generations & Board Lineage (`1988`–`1994`)

| Generation / Lineage                         | Representative PCB Codes & Titles                                                                                                                         | Main CPU & Co-Processors                                                                                                                 | Video & Timing                                                                                                        | Audio / Protection Caveats                                                                                 |
| :------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| **Toaplan Version 1 (`1988`–`1990`)**        | `TP-012`–`TP-019`: _Dash Yarou / Rally Bike_, _Tatsujin / Truxton_, _Hellfire_, _Zero Wing_, _Same! Same! Same! / Fire Shark_, _OutZone_, _Demon's World_ | Motorola `68000` + `Z80` or **`TMS320C10` DSP** (GCX series protection/math: `68000` triggers interrupt & polls `BIO` pin)               | Double-buffered line buffers keyed off vertical counter's low bit; `320×240` vertical/horizontal CRT                  | `YM3812` FM audio (`96 µs` & `384 µs` timer intervals at `3 MHz` verified on PCB)                          |
| **Toaplan Version 2 — Single `GP9001`**      | `TP-020` _Teki Paki_, `TP-021` _Ghox_, `TP-024` _Truxton II / Tatsujin Oh_, `TP-025` _Whoopee!! / Pipi & Bibis_, _Snow Bros. 2_                           | Motorola `68000`; _Truxton II_ has **no sound sub-CPU**; _Ghox_ & _Whoopee!!_ variant use **Hitachi `HD647180` (Z180)** extended I/O MCU | Single **`GP9001` VDP**; `320×240 @ 59.637405 Hz` (`270°` TATE, `13.5 MHz` pixel clock, 15 kHz CRT)                   | _Truxton II_ drives `OKI MSM6295` directly from `68000`, sending phrase commands twice to the same channel |
| **Toaplan Version 2 — Dual `GP9001`**        | `TP-022` _Dogyuun!!_, `TP-023` _Knuckle Bash_, `TP-026` _FixEight_, `TP-027` _V-V / Grind Stormer_, `TP-033` _Batsugun_ / _Batsugun Special_              | Motorola `68000` + **`NEC V25`** (Intel 8088-derived MCU; rare Z80 location-test _Dogyuun_ PCB also dumped)                              | **Dual `GP9001` VDPs** mixed in hardware for layered parallax + dense bullet/sprite budgets; `320×240 @ 59.637405 Hz` | Complex cross-VDP priority mixing (tracked in MAME `gp9001.cpp` `#14949`) + V25 audio/protection           |
| **Eighting / Raizing `GP9001` Continuation** | `RA-MA7893-01`–`ET68-V99`: _Mahou Daisakusen_, _Shippu Mahou Daisakusen_, _Battle Garegga_                                                                | `68000` + Z80/sound variants                                                                                                             | Reuses Toaplan 2 `GP9001` video architecture                                                                          | Direct stylistic & hardware bridge to late-1990s danmaku                                                   |

_Sources:_ [Arcade Database `truxton2`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=truxton2), [`dogyuun`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=dogyuun&lang=en), [`batsugunsp`](https://adb.arcadeitalia.net/?mame=batsugunsp), [Coin-Op Collection MiSTerFPGA](https://github.com/Coin-OpCollection/Distribution-MiSTerFPGA), [Coin-Op Collection OpenFPGA](https://github.com/Coin-OpCollection/Distribution-OpenFPGA), [Coin-Op Collection May 2024](https://www.patreon.com/atrac17/posts/coin-op-presents-104487862), [Coin-Op Collection Jan 2026](https://www.patreon.com/atrac17/posts/coin-op-presents-148132654).

## 3. Architecture Deep Dive

### 3.1 The `GP9001` VDP & Dual-VDP Layer Mixing

Toaplan Version 2 replaced V1's discrete line-buffered video pipeline with the integrated **`GP9001` Video Display Processor**, driven from a **`13.5 MHz` main pixel clock** to output **`320×240` at `59.637405 Hz`** (rotated `270°` for vertical TATE cabinets on 15 kHz CRTs).

- **Single vs. Dual `GP9001`:** Early/mid V2 boards (_Truxton II_, _Teki Paki_, _Ghox_, _Snow Bros. 2_) use one `GP9001`. Late flagship shmups (_Dogyuun_, _V-V / Grind Stormer_, _Batsugun_) bolt **two `GP9001` chips** onto the board, doubling available scroll layers and sprite bandwidth so background bosses, foreground clouds, and high-density bullet curtains can overlap without sprite dropout.
- **Priority Mixing Sensitivity:** Combining outputs from two `GP9001` VDPs requires cycle-exact priority arbitration between tilemaps and sprites across both chips—a longstanding accuracy challenge in software emulation (`mamedev/mame` `toaplan/gp9001.cpp`, actively updated via `cam900:gp9001_pri` PR `#14949` in 2026) ([MAME `gp9001.cpp` CI](https://github.com/mamedev/mame/actions/runs/21905435570)) and FBNeo (_Ghox_ highscore background fix) ([FBNeo `whatsnew.html`](https://github.com/fightcadeorg/fightcade-fbneo/blob/master/whatsnew.html)).

### 3.2 Per-PCB MCU & Audio Fragmentation

Unlike Capcom's standardized CPS-1/CPS-2/CPS-3 QSound architecture, Toaplan iterated its sound and protection hardware almost game-by-game:

- **`TMS320C10` GCX DSP (V1):** Handles protection and math; the `68000` asserts an interrupt to dispatch a command and busy-polls the DSP's `BIO` pin until completion ([Coin-Op Collection Jan 2026](https://www.patreon.com/atrac17/posts/coin-op-presents-148132654)).
- **Direct `68000` → `OKI MSM6295` (_Truxton II_):** Drops the audio sub-CPU entirely. Because game code writes phrase commands twice to the same ADPCM channel during rapid multi-enemy explosions, naive `OKI6295` implementations (including early `JT6295` HDL) ignore the duplicate write and produce audible ADPCM popping ([Coin-Op Collection May 2024](https://www.patreon.com/atrac17/posts/coin-op-presents-104487862)).
- **`HD647180` (Z180) vs. `NEC V25`:** _Ghox_ and a _Whoopee!!_ revision rely on the `HD647180`'s extended address range and I/O ports (breaking Z80-only drop-ins), while _Batsugun_, _Dogyuun_, _FixEight_, _Knuckle Bash_, and _V-V_ use an Intel 8088-derived `NEC V25` MCU.

## 4. `2024`–`2026` Preservation State: MiSTer FPGA, Analogue Pocket & MAME

1. **Coin-Op Collection (`atrac17` & Pramod) Unified K3 Framework (2024–2026):**
   - Consolidates Toaplan V1 (`TP-012`–`TP-019`), Twin Cobra/Wardner/Snow Bros., Toaplan V2 (`TP-020`–`TP-033`), and Eighting/Raizing `GP9001` boards across **MiSTerFPGA** and **Analogue Pocket OpenFPGA** ([Distribution-MiSTerFPGA](https://github.com/Coin-OpCollection/Distribution-MiSTerFPGA), [Distribution-OpenFPGA](https://github.com/Coin-OpCollection/Distribution-OpenFPGA)).
   - **SDRAM Bandwidth & 5-Frame Lag Case Study:** On MiSTerFPGA, clocking the `GP9001` at `94.5 MHz` (`7×` the `13.5 MHz` pixel clock—the platform's SDRAM ceiling) caused the core to run **5 frames behind original hardware** because the `68000` and `GP9001` contended for SDRAM bandwidth. Moving development/validation to Analogue Pocket's memory architecture enabled testing `108 MHz` (`8×`) to eliminate that 5-frame lag ([Coin-Op Collection May 2024](https://www.patreon.com/atrac17/posts/coin-op-presents-104487862)).
   - **2026 Dual-`GP9001` & `NEC V25` Push:** As of January 2026, Pramod configured the `GP9001` HDL module for dual-chip operation (unlocking _Batsugun_, _Dogyuun_, _V-V_, _FixEight_), _Ghox_'s `HD647180` core reached bootable state, and _V-V (Grind Stormer)_ entered hardware validation as the first `NEC V25` entry ([Coin-Op Collection Jan 2026](https://www.patreon.com/atrac17/posts/coin-op-presents-148132654)).
   - **Standalone V1 Open-Source Reference:** [`va7deo/zerowing`](https://github.com/va7deo/zerowing) provides an open-source MiSTer FPGA implementation of Toaplan V1 (_Zero Wing_ / _OutZone_ lineage).
2. **MAME & PCB Documentation (2026):** MAME continues refining `toaplan/gp9001.cpp` priority behavior (`#14949`), DIP/jumper accuracy for _Battle Garegga_ bootlegs (`#11553`), and historical PCB numbering (`#14753`) ([MAME `#14753`](https://github.com/mamedev/mame/issues/14753)).

## 5. Failure Modes & Emulation / Hardware Pitfalls

1. **Hidden Multi-Frame Lag Under Memory Contention:** Even cycle-accurate CPU/VDP logic can silently add **5 frames (~83 ms)** of input-to-photon lag if shared SDRAM arbitration delays frame generation past vblank—fatal for high-speed vertical shmups.
2. **FM Timer & ADPCM Re-Trigger Artifacts:** Uncalibrated `YM3812` timer intervals (`96 µs` / `384 µs` at `3 MHz`) pitch-shift entire soundtracks, while ignoring repeated `OKI MSM6295` phrase triggers on an active channel causes audible popping during dense explosions.
3. **Out-of-Sync ROM Pack Metadata (MRA Coupling):** Storing sprite-lag parameters inside external MRA/ROM-assembly manifests causes silent graphics corruption whenever core parameters change without forcing a ROM manifest rebuild.
4. **Fractional Refresh Drift (`59.637405 Hz` vs. `60.000 Hz`):** Running a `59.637 Hz` vertical shooter at `60.0 Hz` introduces periodic frame-pacing judder (~1 dropped/repeated frame every 2.75 seconds) unless VRR/FreeSync or audio-resampling sync is enabled.

## 6. Cross-Platform, Wasm & Android Implications

- **Portrait / TATE Ergonomics on Android & Mobile:** Toaplan's `270°` vertical `320×240` (`3:4` portrait) canvas maps _naturally_ onto modern smartphones held vertically—leaving generous lower-screen space for low-latency touch/thumb-pad controls without obscuring the playfield.
- **Wasm / WebGPU Determinism:** Reproducing `59.637405 Hz` timing in browsers requires decoupling simulation ticks from `requestAnimationFrame` (`60 Hz` / `120 Hz` displays) using a fixed-timestep accumulator with optional VRR presentation, and strictly bounding WebAudio ring-buffer latency so rapid-fire SFX re-triggers don't click or pop.

## 7. Concrete Lessons for ROC Arcade Catalog (`#28437`)

1. **First-Class Vertical TATE & Fractional Refresh Manifests:** Add explicit `orientation: "tate-270" | "tate-90" | "yoko"` and exact rational refresh fields (e.g., `59.637405 Hz` / `13.5 MHz` pixel clock) to `#28437` cartridge manifests so desktop VRR, cabinet displays, and Android portrait shells configure aspect ratio and pacing automatically.
2. **Dedicated High-Priority Bullet/Hazard Layer Convention:** Inspired by Toaplan's dual-`GP9001` _Batsugun_ architecture, standardize a reserved top-priority sprite/bullet layer in `#28437` shmup templates so parallax backgrounds, explosions, and UI flashes never occlude lethal projectiles.
3. **Deterministic Same-Channel SFX Re-Trigger Spec:** Specify exact voice-stealing and short-ramp de-clicking behavior in the ROC Arcade audio host ABI when a cartridge re-triggers a sample on an active channel on consecutive ticks (avoiding the _Truxton II_ `MSM6295` popping failure mode).
4. **End-to-End Frame-Pipeline Latency Gate:** Treat any unbudgeted frame-buffer delay (like the MiSTer `94.5 MHz` 5-frame lag) as a CI-failing regression for `#28437` action/shmup cartridges by asserting bounded input-to-present frame counts in headless replay tests.

## 8. Primary Sources & References

1. Arcade Database — [`truxton2` (_Truxton II / Tatsujin Oh_)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=truxton2)
2. Arcade Database — [`dogyuun` (_Dogyuun_)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=dogyuun&lang=en)
3. Arcade Database — [`batsugunsp` (_Batsugun - Special Version_)](https://adb.arcadeitalia.net/?mame=batsugunsp)
4. Coin-Op Collection (Patreon / `atrac17`) — [Coin-Op Collection Presents: Toaplan V2](https://www.patreon.com/atrac17/posts/coin-op-presents-104487862) (May 19, 2024)
5. Coin-Op Collection (Patreon / `atrac17`) — [Coin-Op Collection Presents: Sky Shark / Toaplan V1 & V2 K3 & Dual-GP9001 Update](https://www.patreon.com/atrac17/posts/coin-op-presents-148132654) (January 15, 2026)
6. GitHub (`Coin-OpCollection`) — [Distribution-MiSTerFPGA](https://github.com/Coin-OpCollection/Distribution-MiSTerFPGA) & [Distribution-OpenFPGA](https://github.com/Coin-OpCollection/Distribution-OpenFPGA)
7. GitHub (`va7deo/zerowing`) — [Toaplan V1 System for MiSTer FPGA](https://github.com/va7deo/zerowing)
8. GitHub (`mamedev/mame`) — [`toaplan/gp9001.cpp` Priority Updates (`#14949`)](https://github.com/mamedev/mame/actions/runs/21905435570) & [Toaplan PCB Documentation Audit (`#14753`)](https://github.com/mamedev/mame/issues/14753) (2026)
9. GitHub (`fightcadeorg/fightcade-fbneo`) — [FBNeo `whatsnew.html` (`GP9001` & _Knuckle Bash_ fixes)](https://github.com/fightcadeorg/fightcade-fbneo/blob/master/whatsnew.html)
