# CAVE CV1000 (`CV1000-B` & `CV1000-D`) SH-3 Danmaku Arcade Hardware: Altera `EP1C12` FPGA Blitter, Dual Blitter/CPU Slowdown Physics, `60.018381 Hz` Timing, NAND Bad Blocks & ROC Arcade Catalog (`#28437`) Lessons

- **Lane**: Research Library Lane 1 — Games & Engines (`research-library-lane1`)
- **Series**: `research-library-lane1-b164-v1`
- **Status**: Living Reference (`2026-12-29`)
- **Related Issues**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary & Historical Context

The **CAVE CV1000** (commonly called the **CAVE SH-3** board, active **2004–2012** from *Mushihimesama* through *DoDonPachi SaiDaiOuJou*) was a low-cost, licensed JAMMA arcade platform tailored almost exclusively to CAVE's 2D bullet-hell ("danmaku") shoot-'em-ups ([Nicole Express — A Last Gasp of 2D: The Cave CV1000](https://nicole.express/2022/games-made-in-a-cave.html); [NamuWiki — CV1000](https://en.namu.wiki/w/CV1000)). After outgrowing the IGS PolyGame Master (PGM), CAVE needed an inexpensive single-PCB 2D board that could push hundreds of simultaneous alpha-blended bullets and explosions without paying for a 3D arcade GPU or abandoning Japan's installed base of JAMMA CRT cabinets.

Rather than using legacy tilemap + palette-RAM ASICs, CV1000 paired a Renesas/Hitachi **SH-3** CPU with an **Altera Cyclone `EP1C12` FPGA** implementing a **direct 15-bit unpaletted RGB5551 framebuffer blitter** backed by `128 MB` of NAND Flash ([MAME `src/mame/cave/cv1k.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/cave/cv1k.cpp)). For the **ROC Arcade Catalog (`#28437`)**, CV1000 is an essential case study in **deterministic slowdown as a core gameplay mechanic**, non-integer CRT timing (`60.0183806291 Hz`), and why archival preservation fails when software depends on fragile hardware quirks.

## 2. Verified Hardware Architecture (`CV1000-B` vs. `CV1000-D`)

All chip identifiers, memory capacities, and timing constants below are verified from [MAME `src/mame/cave/cv1k.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/cave/cv1k.cpp), [Nicole Express](https://nicole.express/2022/games-made-in-a-cave.html), and [NamuWiki — CV1000](https://en.namu.wiki/w/CV1000).

| Subsystem | Verified Specification (`CV1000-B` / `CV1000-D`) | Architectural Notes |
| --- | --- | --- |
| **Main CPU** | Renesas/Hitachi **SH-3** (`SH7709S` family) clocked at **`102.4 MHz`** in MAME `cv1k.cpp` *(note: early secondary articles often cite 133 MHz from the SH-3 family ceiling)* | Sits architecturally between Sega Saturn's SH-2 and Dreamcast/NAOMI's SH-4; no hardware FPU, relying on integer/fixed-point math. |
| **GPU / Blitter** | **Altera Cyclone `EP1C12` FPGA** implementing a hardware framebuffer blitter | Direct **15-bit RGB (5-5-5) + 1-bit alpha** unpaletted framebuffer; supports hardware alpha blending and draws up to `32` pixels outside the visible area in VRAM ([`buffi` Blitter Research](https://www.arcade-projects.com/threads/research-into-cv1000-blitter-performance-and-behavior.24385/)). |
| **Display & Exact Timing** | `320×240` (`240×320` TATE vertical orientation); `262` total lines (`3` vsync, `19` empty), `407` pixels/line (`29` hsync, `58` empty), `6.4 MHz` pixel clock → **`60.0183806291 Hz`** (`6,400,000 / (262 * 407)`) | Verified via logic analyzer (`buffis/cv1k_research`) and codified in MAME `cv1k.cpp`; MAME `0.285` (Jan 2026) further refined `cv1k.cpp`/`cv1k_v.cpp` refresh timing and fixed 1/4-sec IRQs to fire on scanline `256` ([MAME `0.285`](https://bbs.xqemu.cn/thread-9080-1-1.html)). |
| **RAM & Program Flash** | Video RAM: `64 MB` (`32 MB × 2`). Main RAM (`U1`): `8 MB` (`CV1000-B`) → **`16 MB`** (`CV1000-D`). Program NOR Flash (`U4`): `2 MB` (`CV1000-B`) → **`4 MB`** (`CV1000-D`). | `CV1000-D` ("SH3B PCB", introduced with *DoDonPachi Daifukkatsu* and later titles) doubled `U1` RAM and `U4` program ROM, updated FPGA firmware (incompatible with `CV1000-B`), and dropped the RTC battery. |
| **Graphics & Sound Storage** | `U2` Graphics NAND Flash: `128 MB` (`K9F1G08U0M` + 2 allowed device codes). `U23`–`U24` Sound NOR Flash: `2 × 4 MB` (`MBM 29DL321`, `32 Mbit` CMOS 3.0V). | Direct unpaletted 15-bit sprite data in `U2` eliminated palette-slot limits at the cost of large NAND storage. |
| **Audio** | **Yamaha `YMZ770C-F`** (AMMS-A @ `16.384 MHz`, `8` channels, `16 kHz` max sample rate, MP2 lossy compression) | Originally built for pachinko/pachislot machines; wired **mono** through an onboard JAMMA audio amplifier. |
| **I/O & Misc** | Standard **JAMMA** edge connector; `RTC 9701` (4 kbit EEPROM) + `CR2450` battery (`C126`, powers the garden clock in *Ibara*) on `CV1000-B`; Altera `EPM7032` CPLD (`U13`); `P4` JTAG header; optional `P5` RS-232 (`MAX3244E`) for touchscreen mahjong titles. | Retaining JAMMA minimized cabinet upgrade costs for arcade operators in 2004–2012. |

## 3. Dual Slowdown Physics: Why "Too Fast" Breaks Bullet-Hell Games

In high-level danmaku play (*Mushihimesama Futari*, *Espgaluda II*, *DoDonPachi Daifukkatsu*, *Akai Katana*), hardware slowdown is not an unwanted bug—it is an **implicit gameplay contract** that gives players reaction time to thread dense bullet patterns ("bullet time"). Early emulators ran CV1000 games at unthrottled 60 fps, rendering late-stage patterns dramatically harder than on original PCBs and forcing players to hand-tune arbitrary CPU/blitter percentages ([r/shmups — CV1000 Blitter/CPU speeds](https://www.reddit.com/r/shmups/comments/1hx240d/blittercpu_speeds_on_cv1000_games/)).

Logic-analyzer measurements on real PCBs by **`buffi`** ([CV1000 Blitter Research, Dec 2022](https://buffis.com/research/cv1000-blitter-research/); [CV1000 CPU Slowdown Investigated, Jan 2023](https://buffis.com/research/cv1000-cpu-slowdown-investigated/)) proved that CV1000 slowdown arises from **two distinct hardware bottlenecks**:

1. **FPGA Blitter Busy-Wait Slowdown**: When overlapping sprites, alpha-blended lasers, and particle bursts exceed the `EP1C12` blitter's per-frame fill budget, the blitter stays busy past VSYNC; modeling command completion time before returning "Ready" (merged in **MAME `0.254`**, Apr 2023) reproduces PCB blitter stalls without crude static hacks ([MAME `v0.254`](https://www.emu-france.com/news/75214-multi-mame-v0-254/)).
2. **SH-3 CPU + RAM Bus (`CS3`) Slowdown**: Logic captures of `CKIO`, `IRQ2` (VSYNC), `BREQ`, and `CS3` (RAM chip-select) in *Akai Katana* (Spirit mode bullet reflection) proved that even with modest blitter load, heavy CPU logic keeps `CS3` active past the next `IRQ2` pulse. The CPU misses the VSYNC interrupt and spin-waits until the following VSYNC—cleanly halving the update rate for that frame.

## 4. Failure Modes, Preservation Friction & Cross-Platform Implications

- **Defective Factory `U2` NAND Chips & Device-Code Locks**: Per [MAME `cv1k.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/cave/cv1k.cpp), CAVE routinely programmed `U2` graphics ROMs onto **defective NAND flash chips**, mapping around factory bad blocks, while game logic enforces a manufacturer check allowing only `K9F1G08U0M` and two other device codes. Reading or reflashing `U2` via the `P4` JTAG header takes roughly **3 days** and requires manual bad-block remapping ([Nicole Express](https://nicole.express/2022/games-made-in-a-cave.html)).
- **Commercial Licensing Takedowns**: MAME `0.240` (2022) removed *Akai Katana* and *DoDonPachi Daifukkatsu* / *Maximum* support following a request from **exA-Arcadia** ([NamuWiki — CV1000](https://en.namu.wiki/w/CV1000)), underscoring how active commercial arcade re-releases constrain upstream open-source preservation.
- **Mobile / Android & Wasm Performance**: Accurate SH-3 cache/bus + FPGA blitter timing emulation is CPU-heavy on mobile ARM64 (even modern Android RetroArch cores struggle to keep full speed with MAME's accurate `cv1k.cpp`/`sh7709s.cpp` bus model compared to looser HLE/FBNeo approximations) ([`mame2003-plus-libretro#751`](https://github.com/libretro/mame2003-plus-libretro/issues/751)). Conversely, a **native** bullet-hell engine (like ROC Arcade on Wasm/Android) does not need cycle-accurate SH-3 emulation—it only needs deterministic logical slowdown!

## 5. Concrete Lessons for the ROC Arcade Catalog (`#28437`)

1. **Model Bullet-Hell Slowdown Explicitly in Pure Simulation State**: Never rely on accidental GPU overdraw or CPU frame-drops to create danmaku "bullet time." Instead, expose a deterministic, pure-Roc **`slowdown_budget`** (e.g., scaling fixed-point entity step rates or inserting deterministic half-rate frames whenever active bullet/explosion density crosses a calibrated threshold) so desktop, Wasm, and Android players experience identical timing and reproducible replays.
2. **Adopt Unpaletted `RGB5551` / `RGBA8` Direct-Blit Sprites with Native TATE (`240×320`) Support**: CV1000 proved that dropping palette-slot management in favor of direct-color alpha-blended sprites dramatically simplifies dense bullet/explosion art pipelines. ROC Arcade's display contract should treat **TATE (`3:4` vertical, e.g. `240×320`)** as a first-class orientation alongside landscape `4:3` (`320×240` / `384×224`), especially for portrait Android phones!
3. **Decouple Canonical Tick Rate (`60.018 Hz` / `60 Hz`) from Host Refresh**: Like CPS-3 (`59.599491 Hz`), CV1000's `60.018381 Hz` clock proves that arcade cabinets rarely run at exact `60.000 Hz`. ROC Arcade's host loop should accumulate fixed-step simulation ticks independently of `60/90/120 Hz` host displays while keeping input-to-photon latency minimal.
4. **Ship Open, Integrity-Verified Asset Bundles**: Avoid CV1000's fragile `U2` NAND bad-block and manufacturer-ID traps by packaging ROC Arcade cartridges as flat, content-addressed, checksum-verified bundles with zero hardware-ID checks.

## 6. Verified Facts vs. Engineering Recommendations

- **Verified Facts**: All CV1000 hardware specifications (`SH-3` @ `102.4 MHz` in MAME `cv1k.cpp`, Altera `EP1C12` FPGA 15-bit RGB5551 blitter, `YMZ770C-F` `16.384 MHz` mono audio, `CV1000-B` vs. `CV1000-D` RAM/ROM/battery differences, `60.0183806291 Hz` video timing, `U2` `K9F1G08U0M` bad-block/device-code checks, `buffi`'s dual blitter + `CS3` CPU slowdown captures, MAME `0.254`/`0.285` updates, and exA-Arcadia's MAME `0.240` removal request) are directly verified from the primary sources below.
- **Engineering Recommendations**: Section 5's deterministic `slowdown_budget` contract, first-class TATE portrait support for Android, and decoupled tick loop are architectural recommendations for `developing-today/code` (`#28437`).

## 7. Primary Sources & Cross-References

### Primary External Sources
- [MAME `src/mame/cave/cv1k.cpp` (hardware notes, `CV1000-B`/`D`, `U2` NAND, `60.0183806291 Hz` timing)](https://github.com/mamedev/mame/blob/master/src/mame/cave/cv1k.cpp)
- [`buffi` — Research into CV1000 Blitter Performance and Behavior (Dec 30, 2022)](https://buffis.com/research/cv1000-blitter-research/)
- [`buffi` — CV1000 CPU Slowdown Investigated (Jan 11, 2023)](https://buffis.com/research/cv1000-cpu-slowdown-investigated/)
- [Nicole Express — A Last Gasp of 2D: The Cave CV1000 (Oct 23, 2022)](https://nicole.express/2022/games-made-in-a-cave.html)
- [NamuWiki — CV1000 Hardware & MAME `0.240` History (Nov 12, 2026)](https://en.namu.wiki/w/CV1000)
- [MAME `0.285` Release Notes (`cv1k.cpp` / `cv1k_v.cpp` refresh & scanline `256` IRQ fix, Jan 2026)](https://bbs.xqemu.cn/thread-9080-1-1.html)
- [Emu-France — MAME `v0.254` (`cv1k` blitter performance, Apr 27, 2023)](https://www.emu-france.com/news/75214-multi-mame-v0-254/)
- [`libretro/mame2003-plus-libretro#751` — CV1000 SH-3/Blitter Accuracy & Android Performance](https://github.com/libretro/mame2003-plus-libretro/issues/751)

### Related Lane 1 Catalog Documents
- [exA-Arcadia & JVS/JAMMA Arcade Hardware Standards (2025–2026): 1-Frame I/O, 4-Slot Cartridges & 60 Hz Cabinet Contracts](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
- [Butano Modern C++20 GBA Homebrew Engine: Zero-Heap Pools, Fixed-Point, HDMA & mGBA Workflow](./butano-modern-cpp20-gba-homebrew-engine-zero-heap-pools-fixed-point-hdma-and-mgba-workflow-for-roc-arcade-2026.md)
- [DOSBox Staging `0.81`–`0.83.1`: CRT Colour, VRR Presentation, Nuked-SC55 & Fixed Cycles](./dosbox-staging-081-to-0831-2024-2026-crt-colour-vrr-presentation-nuked-sc55-clap-and-fixed-cycles-for-roc-arcade-2026.md)
- [BizHawk `2.10`–`2.11.1` (Dec 2026): Waterbox Determinism, BK2, TAStudio & Lua Automation](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md)
- [Easel (Dec 2026): 100% Incremental Rollback Netcode & Language-Level Determinism vs. GGRS](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md)
