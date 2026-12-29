# Toaplan V2 & Raizing / Eighting (`GP9001`) Arcade Hardware Architecture (1991–1999): `MC68000`, Dual-`GP9001` Compositing, `HD647180` / `V25` Protection, `YMZ280B` Audio, `59.4 Hz`–`59.64 Hz` Timing, MiSTer FPGA K3 Cores, and ROC Arcade Lessons

- **Slug**: `toaplan-v2-and-raizing-8ing-gp9001-arcade-hardware-architecture-68000-dual-vdp-v25-hd647180-ymz280b-594hz-mister-fpga-k3-and-roc-arcade-lessons-2026`
- **Category**: Games & Engines (Lane 1)
- **Status**: Completed (2026-12-29)
- **Last Researched**: 2026-12-29
- **Next Refresh**: 2027-06-29
- **Refs**: `#20785`, `#28437`
- **Related Catalog Articles**:
  - [Cave CV1000 SH-3 Danmaku Arcade Hardware & `60.018 Hz` Timing (2026)](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)
  - [Irem M72 & M92 Arcade Hardware Architecture (`55.017 Hz` vs. `60.012 Hz`, 2026)](./irem-m72-and-m92-arcade-hardware-architecture-nec-v30-v33-v35-ga20-ga23-55017hz-vs-60012hz-timing-mister-fpga-and-roc-arcade-lessons-2026.md)
  - [Neo Geo MVS/AES & Capcom CPS-1 / CPS-2 Arcade Hardware Architecture (2026)](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
  - [Sega System 16 (16A/16B) Arcade Hardware, `YM2151`, and `FD1089`/`FD1094` (2026)](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md)
  - [Taito F3 Package System Arcade Hardware & MiSTer FPGA (2026)](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)
  - [Furnace Tracker 0.6.8–0.7 Multi-System Arcade Sound Chips & VGM Pipeline (2026)](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md)

## 1. Executive Summary

**Toaplan V2** ("Toaplan 2nd generation hardware", 1991–1994) and its direct **Raizing / Eighting** continuation (1993–1999) form the architectural bridge between 16-bit `MC68000` arcade boards and modern bullet-hell (_danmaku_) design. Centered on Toaplan's custom **`GP9001` VDP** (Video Display Processor) clocked at `27 MHz`, the platform powered Toaplan's final golden era—_Teki Paki_ (1991), _Truxton II_ / _Tatsujin Oh_ (1992), _Dogyuun!!_ (1992), _FixEight_ (1992), _Grind Stormer_ / _V-Five_ (1993), _Batsugun_ (1993, widely credited as the first modern danmaku), and _Snow Bros. 2_ (1994)—and, through Toaplan's engineering collaboration with Raizing, powered Shinobu Yagawa's legendary _Bat_ trilogy and fantasy shmups: _Sorcer Striker_ (`RA-MA7893-01`, 1993), _Kingdom Grandprix_ (`RA-MA9402-03`, 1994), _Battle Garegga_ (`RA9503`, 1996), _Armed Police Batrider_ (`RA9704`, 1998), and _Battle Bakraid_ (`ET68-V99`, 1999) ([NamuWiki Toaplan V2](https://en.namu.wiki/w/%ED%86%A0%EC%95%84%ED%94%8C%EB%9E%9C%202%EC%84%B8%EB%8C%80%20%ED%95%98%EB%93%9C%EC%9B%A8%EC%96%B4), [Coin-OpCollection MiSTerFPGA](https://github.com/Coin-OpCollection/Distribution-MiSTerFPGA)).

For the **ROC Arcade Catalog (`#28437`)**, Toaplan V2 / Raizing hardware offers four unusually high-leverage engineering lessons:

1. **Clean 2D Tile/Sprite Contract**: `320×240` (`240×320` TATE), 3 scrollable `512×512` tilemaps (`16×16` tiles, 4bpp / 15 colors + transparent), up to `256` sprites per `GP9001` (`8×8` to `128×128`), and 2,048 colors from 15-bit RGB—comparable in discipline to CPS-1 while allowing dual-`GP9001` stacking on high-budget boards.
2. **Non-Standard Frame Pacing & Framebuffer-Rotation Latency**: Native refresh rates sit at **`59.64 Hz`** (Toaplan V2) and **`59.4 Hz`** (`~16.84 ms` frame period on Raizing boards), where naive TATE framebuffer rotation adds a full extra frame of input lag ([atrac17 Coin-Op Collection, Mar 2025](https://www.patreon.com/atrac17/posts/coin-op-presents-125520453)).
3. **Preservation & Accuracy Pitfalls (2025–2026)**: Both MAME (`toaplan/gp9001.cpp`, still receiving priority fixes such as `gp9001_pri` PR `#14949` in 2026) and MiSTer FPGA cores ([psomashekar/Raizing_FPGA](https://github.com/psomashekar/Raizing_FPGA), [TheJesusFish/Arcade-Raizing_MiSTer](https://github.com/TheJesusFish/Arcade-Raizing_MiSTer), [Coin-Op Collection K3](https://www.patreon.com/atrac17/posts/coin-op-presents-125520453)) struggled with multi-VDP priority mixing, `GP9001` pipeline lag (solved in 2025 via an MRU cache eliminating a 5-frame lag bug), and `HD647180`/`V25` MCU protection.
4. **In-Game Telemetry & Dynamic Rank Architecture**: _Battle Garegga_ and _Batrider_ pioneered continuous hidden-rank feedback loops, inspiring modern M2 ShotTriggers and 2025 FPGA overlay widgets/gadgets—a pattern worth baking directly into ROC Arcade's debug/spectator HUD.

---

## 2. Hardware Architecture & PCB Variants

### 2.1 Core Specification Summary

| Subsystem                   | Toaplan V2 (1991–1994)                                                                               | Raizing / Eighting on Toaplan V2 (1993–1999)                                                                                    |
| --------------------------- | ---------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| **Main CPU**                | Motorola `MC68000` @ `10–16 MHz` (`16 MHz` on _Batsugun_ TP-030)                                     | Motorola `MC68000` @ `16 MHz`                                                                                                   |
| **Main ROM / RAM**          | `128 KB`–`2 MB` ROM; `16 KB`–`64 KB` RAM                                                             | Up to `2 MB`+ banked ROM; `64 KB` work RAM                                                                                      |
| **Video (`VDP`)**           | **1 or 2× `GP9001`** @ `27 MHz` (dual-VDP on _Dogyuun!!_, _Batsugun_, _V-Five_, _FixEight_)          | **1× `GP9001`** @ `27 MHz` + optional `512×256` `8×8` text layer                                                                |
| **Resolution & Refresh**    | `320×240` (`240×320` TATE), **`59.64 Hz`**                                                           | `320×240` (`240×320` TATE), **`59.4 Hz`** (`~16.84 ms`/frame)                                                                   |
| **Tilemaps (per `GP9001`)** | 3× `512×512` (`16×16` tiles, 4bpp: 15 colors + transparent)                                          | 3× `512×512` (`16×16` tiles) + optional `8×8` raster text layer                                                                 |
| **Sprites (per `GP9001`)**  | Up to `256` per screen (`8×8` to `128×128`, 4bpp)                                                    | Up to `256` per screen (`8×8` to `128×128`, 4bpp)                                                                               |
| **Palette**                 | `2,048` on-screen colors from 15-bit RGB (`32,768`): 1,024 shared + 1,024 tilemap-dedicated          | Same `GP9001` 15-bit RGB palette split                                                                                          |
| **Sound / Protection CPU**  | `Z80`, Hitachi `HD647180` (Z180 MCU, 16 KB internal ROM / 512 B RAM), or NEC `V25` @ `16 MHz`        | `Z80` (`4 MHz`+) on _Sorcer Striker_–_Batrider_; direct `68000` / `YMZ280B` on _Battle Bakraid_                                 |
| **Sound Synthesis**         | `YM3812` (OPL2) or `YM2151` (OPM @ `3.375 MHz` on _Batsugun_) + 1–2× `OKI MSM6295` ADPCM (`1–4 MHz`) | `YM2151` + 1–2× `OKI MSM6295` (_Garegga_, _Batrider_); `Yamaha YMZ280B` (8-ch ADPCM/PCM, up to `16 MB` ROM) on _Battle Bakraid_ |
| **PCB Identifiers**         | `TP-020`, `TP-024`, `TP-025`, `TP-030` (_Batsugun_), `TP-033`                                        | `RA-MA7893-01`, `RA-MA9402-03`, `RA9503`, `RA9704`, `ET68-V99`                                                                  |

_(Primary references: [NamuWiki Toaplan 2nd Gen Hardware](https://en.namu.wiki/w/%ED%86%A0%EC%95%84%ED%94%8C%EB%9E%9C%202%EC%84%B8%EB%8C%80%20%ED%95%98%EB%93%9C%EC%9B%A8%EC%96%B4), [GamesDatabase Batsugun MAME XML](https://www.gamesdatabase.org/mame-rom/batsugun), [VGMRips Toaplan 2](https://vgmrips.net/packs/system/toaplan/toaplan-2?letter=B), [Coin-OpCollection Distribution-MiSTerFPGA](https://github.com/Coin-OpCollection/Distribution-MiSTerFPGA))._

### 2.2 Dual-`GP9001` Compositing & Priority Mixing

Toaplan's marquee 1992–1993 shmups (_Dogyuun!!_, _FixEight_, _Grind Stormer_ / _V-Five_, _Batsugun_) doubled the graphics hardware by placing **two `GP9001` VDPs** on the PCB—effectively delivering 6 scrolling `512×512` tilemap planes and up to 512 sprites without redesigning the silicon. However, external discrete mixing logic combines the two VDPs' pixel streams based on priority bits. This hardware mixing proved notoriously subtle to emulate accurately: MAME's `toaplan2.cpp` / `gp9001.cpp` underwent multi-year priority rewrites for _Batsugun_ tile-vs-tile and sprite-vs-sprite ordering ([MAME `gp9001.cpp` PR #14949, 2026](https://github.com/mamedev/mame/actions/runs/21905435568); [Batsugun MAME history](https://www.gamesdatabase.org/mame-rom/batsugun)).

### 2.3 Protection MCUs (`HD647180` & NEC `V25`)

Several Toaplan V2 boards used microcontroller-hosted sound/I/O subsystems to deter bootlegging:

- **Hitachi `HD647180`** (Z180-family MCU with 16 KB internal mask ROM and 512 B internal RAM): Used on _Teki Paki_, _Ghox_, and _Whoopee!!_ / _Pipi & Bibis_. For years, MAME had to substitute bootleg Z80 sound ROMs until the `caps0ff` decapping project extracted the internal `HD647180` ROMs in December 2016 ([VGMRips Teki Paki](https://vgmrips.net/packs/pack/teki-paki-toaplan-2); [`toaplan2.c` notes](https://github.com/lantus/mame-nx/blob/master/src/drivers/toaplan2.c)).
- **NEC `V25`** (`16 MHz`, x86-compatible MCU with register banks): Used on _Batsugun_ (`TP-030`), where the `68000` uploads unencrypted sound/control code into the `V25`. Proper interrupt and register-bank emulation was required in MAME before _Batsugun_ music and SFX ran cleanly without excessive CPU interleaving ([GamesDatabase Batsugun](https://www.gamesdatabase.org/mame-rom/batsugun)).

### 2.4 Audio Evolution: `YM2151` + `OKIM6295` to `YMZ280B`

Early Toaplan V2 titles paired `YM3812` or `YM2151` FM synthesis with fixed-rate `OKI MSM6295` 4-bit ADPCM (`4` channels). By _Battle Bakraid_ (`ET68-V99`, 1999), Eighting/Raizing transitioned to the **Yamaha `YMZ280B`**—an 8-channel variable-frequency ADPCM / 8-bit / 16-bit PCM synthesizer (`0.172–44.1 kHz` ADPCM, `0.172–88.2 kHz` PCM, addressing up to `16 MB` sample ROM)—the exact chip family later adopted on Cave's `68000` boards ([NamuWiki](https://en.namu.wiki/w/%ED%86%A0%EC%95%84%ED%94%8C%EB%9E%9C%202%EC%84%B8%EB%8C%80%20%ED%95%98%EB%93%9C%EC%9B%A8%EC%96%B4); [atrac17](https://www.patreon.com/atrac17/posts/coin-op-presents-125520453)).

---

## 3. History, Evolution & Game Design Legacy

1. **Birth of Modern Danmaku (_Batsugun_, 1993)**: Toaplan's final shmup before its 1994 bankruptcy introduced dense, structured bullet patterns, tight hitboxes, and a non-endless clearable loop (_Batsugun Special Version_ added a 3rd auto-fire button and shield mechanics). Ex-Toaplan staff immediately founded **Cave** (who carried `68000` + `YMZ280B` into _DoDonPachi_ and later `SH-3` into [CV1000](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)), **Gazelle**, **Takumi**, and **8ing / Raizing**.
2. **Dynamic Rank & High-Contrast Shmup Ergonomics (_Battle Garegga_, 1996; _Batrider_, 1998; _Bakraid_, 1999)**: Running on the same `GP9001` silicon, Shinobu Yagawa pushed `MC68000` gameplay systems to an extreme: every shot fired, item collected, and frame survived incremented a hidden **rank** counter that scaled enemy bullet speed and density, forcing deliberate medal-chaining and suicide rank-control strategies. Because _Garegga_'s desaturated military palette made shrapnel bullets hard to read, later community ROM patches (`zakk` ROMs) and M2's ShotTriggers port added bullet-visibility palettes and live rank-meter gadgets ([Shmups Wiki: Battle Garegga](https://shmups.wiki/library/Battle_Garegga); [atrac17](https://www.patreon.com/atrac17/posts/coin-op-presents-125520453)).

---

## 4. Current Preservation State (MAME & 2025–2026 MiSTer FPGA)

| Project                                                                                                                                                                                                   | Target                  | License                    | 2025–2026 Status & Verified Technical Milestones                                                                                                                                                                                                                                                                                            |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **MAME (`toaplan2.cpp` / `gp9001.cpp`)**                                                                                                                                                                  | Cross-platform software | GPLv2+                     | Full Toaplan V2 & Raizing library playable; ongoing accuracy work including 2026 `gp9001.cpp` priority updates ([PR #14949](https://github.com/mamedev/mame/actions/runs/21905435568)) and DIP/jumper fixes for `bgaregga` bootlegs ([#11553](https://github.com/mamedev/mame/commits?before=c727a7475f577ba144b479d62c266037d2cb4013+35)). |
| **[`psomashekar/Raizing_FPGA`](https://github.com/psomashekar/Raizing_FPGA)**                                                                                                                             | MiSTer FPGA             | GPLv3                      | Original 3-core split (`garegga`, `batrider`, `bakraid`) using `JTFrame` template, `nullobject`'s Scala-generated `YMZ280B` Verilog, and `93C66`-compatible `JT9346` EEPROM. **Archived Feb 9, 2025**.                                                                                                                                      |
| **[`Coin-OpCollection/Distribution-MiSTerFPGA`](https://github.com/Coin-OpCollection/Distribution-MiSTerFPGA)** ([Mar 2025 K3 release](https://www.patreon.com/atrac17/posts/coin-op-presents-125520453)) | MiSTer FPGA             | Distribution binaries / K3 | Major 2025 rewrite per PCB (`RA-MA7893-01` through `ET68-V99` + Toaplan 2 `TP-020`/`024`/`025`/`033`): added **MRU cache eliminating a 5-frame `GP9001` lag bug**, `128 MHz` CAS2 `xsd64` SDRAM controller, improved `Easy68K` `DTACK` timing, new `MSM6295`/`YMZ280B` cores, `.nvram` high-score hooks, and live rank widgets.             |
| **[`TheJesusFish/Arcade-Raizing_MiSTer`](https://github.com/TheJesusFish/Arcade-Raizing_MiSTer)**                                                                                                         | MiSTer FPGA             | GPLv3                      | Active open-source fork of `psomashekar/Raizing_FPGA` consolidating all 5 Raizing titles into a single `Arcade-Raizing` core (dispatched via MRA ROM index 0 selector byte) + **save-state support** ported from WickerWaka's Taito F2/PGM work.                                                                                            |

---

## 5. Failure Modes & Hardware/Emulation Traps

1. **5-Frame `GP9001` Pipeline Lag in Naive FPGA Ports**: Early FPGA implementations of `GP9001` suffered up to 5 frames of video pipeline lag due to SDRAM contention; resolving this required a dedicated **MRU sprite/tile cache** and `128 MHz` CAS2 SDRAM timing ([atrac17, Mar 2025](https://www.patreon.com/atrac17/posts/coin-op-presents-125520453)).
2. **TATE Rotation Framebuffer Latency (`+16.84 ms`)**: Rotating `240×320` vertical shmups onto a `16:9` horizontal monitor via a scaler framebuffer introduces at least one full frame (`~16.84 ms` at `59.4 Hz`) of extra input latency compared to native rotated CRT/direct-video output.
3. **POST / Work RAM Check Failures When Patching Cheats**: On Raizing PCBs (_Battle Garegga_), enabling MAME-style memory cheats before boot completes triggers a `WORK RAM ERROR` during POST unless POST checks are explicitly bypassed (as in Special/boot-skip configurations or `zakk` ROMs).
4. **Audio Level/Panning Drift on `YMZ280B` (_Battle Bakraid_)**: Historically, MAME's `toaplan2` driver noted broken sound levels, panning, and fading in _Battle Bakraid_ due to unverified analog mixing/attenuation curves around the `YMZ280B` output stage ([`toaplan2.c`](https://github.com/lantus/mame-nx/blob/master/src/drivers/toaplan2.c)).

---

## 6. Cross-Platform, Wasm & Android Implications

- **Deterministic Fixed-Timestep Simulation vs. `59.4 Hz`/`59.64 Hz` Display Clocks**: On 60 Hz / 120 Hz Android displays and browser `requestAnimationFrame` (Wasm), running a `59.4 Hz` simulation lock-stepped to `60.0 Hz` speeds gameplay up by `~1.0%` and breaks audio buffer sync unless the host uses either dynamic audio rate control (Libretro/RetroArch style) or variable refresh rate (VRR / `120 Hz` fractional pacing).
- **Wasm & Mobile TATE Rendering**: Never rotate a 2D arcade game by copying an intermediate CPU framebuffer (which adds 1 frame of latency). In WebGPU / SDL3 / Android Vulkan hosts, apply a zero-cost `90°` vertex/UV transform in the final present pass so TATE orientation incurs **zero** extra frame latency.

---

## 7. Concrete Relevance to `developing-today/code` (ROC Arcade Catalog `#28437`)

1. **ROC Arcade 2D Rendering Budget Reference ("GP9001 Profile")**:
   - The `GP9001` hardware envelope—`320×240` (or `240×320` TATE), 3 scrollable tile layers, 1 `8×8` HUD/text overlay, `256` sprites (`8×8`–`128×128`), and explicit integer layer/sprite priority keys—is an ideal reference constraint profile for ROC Arcade's pure-functional 2D cartridge ABI. Unlike dual-`GP9001` discrete mixing (which caused decades of emulation bugs), ROC Arcade's host should define a **single, total-order `(layer_id, priority, draw_order)` sort key** from day one.
2. **Built-In Telemetry / Gadget Overlay Hook (Inspired by _Battle Garegga_ / M2 / K3 FPGA)**:
   - Rather than bolting external memory-peeking cheats onto cartridges (which break POST checks on real hardware), ROC Arcade's cartridge ABI can expose an **optional, read-only telemetry struct** (e.g., `rank`, `chain_timer`, `hitbox_overlay_enabled`, `frame_budget_us`) rendered in the sidebars of `16:9` displays during `3:4` TATE gameplay—turning unused pillarbox space into zero-latency M2-style shmup gadgets.
3. **Zero-Latency TATE Rotation Contract**:
   - Mandate GPU-pass UV/projection rotation (never a staging framebuffer copy) in `doc/roc-arcade-program/` host specs so vertical arcade cartridges hit single-frame input-to-photon latency on both Wasm and Android.

---

## 8. Verified Facts vs. Open Questions

- **Verified Facts**: `MC68000` (`10–16 MHz`), `GP9001` (`27 MHz`, `320×240`, 3× `512×512` tilemaps, `256` sprites, 15-bit RGB / 2,048 colors), `HD647180` / `V25` protection MCUs, `YM2151` / `OKI MSM6295` / `YMZ280B` audio, `59.4 Hz` (`~16.84 ms`) / `59.64 Hz` refresh rates, MAME `gp9001.cpp` PR `#14949`, `psomashekar/Raizing_FPGA` Feb 2025 archival, `Coin-Op Collection` Mar 2025 K3 MRU-cache 5-frame-lag fix, and `TheJesusFish/Arcade-Raizing_MiSTer` unified core with save states are verified from primary repositories and technical posts.
- **Open Questions**: Exact cycle-accurate `GP9001` bus wait-state tables during simultaneous sprite DMA and `68000` VRAM writes remain undocumented outside HDL reverse-engineering; direct hardware latency measurements comparing `TheJesusFish/Arcade-Raizing_MiSTer` vs. `Coin-Op Collection` K3 cores have not been independently published.

---

## 9. Primary References

1. MAME `toaplan/gp9001.cpp` priority updates (PR `#14949`, 2026): [mamedev/mame@9e2c18c CI run](https://github.com/mamedev/mame/actions/runs/21905435568) and `toaplan/toaplan2.cpp` commits: [mamedev/mame commits](https://github.com/mamedev/mame/commits?before=c727a7475f577ba144b479d62c266037d2cb4013+35).
2. `Coin-Op Collection` / `atrac17` — _Coin-Op Collection Presents: Raizing FPGA & more_ (Mar 31, 2025, K3 framework, MRU cache 5-frame fix, `59.4 Hz` / `16.84 ms` latency, `YMZ280B`, rank widgets): [Patreon Technical Post](https://www.patreon.com/atrac17/posts/coin-op-presents-125520453) and [Coin-OpCollection/Distribution-MiSTerFPGA](https://github.com/Coin-OpCollection/Distribution-MiSTerFPGA).
3. Open-source Raizing MiSTer FPGA cores — [psomashekar/Raizing_FPGA](https://github.com/psomashekar/Raizing_FPGA) (archived Feb 2025) and [TheJesusFish/Arcade-Raizing_MiSTer](https://github.com/TheJesusFish/Arcade-Raizing_MiSTer) (consolidated core + save states).
4. Hardware & ROM technical documentation — [NamuWiki: Toaplan 2nd Generation Hardware](https://en.namu.wiki/w/%ED%86%A0%EC%95%84%ED%94%8C%EB%9E%9C%202%EC%84%B8%EB%8C%80%20%ED%95%98%EB%93%9C%EC%9B%A8%EC%96%B4), [GamesDatabase: Batsugun MAME XML & History](https://www.gamesdatabase.org/mame-rom/batsugun), [VGMRips: Toaplan 2](https://vgmrips.net/packs/system/toaplan/toaplan-2?letter=B), [VGMRips: Teki Paki (`HD647180`)](https://vgmrips.net/packs/pack/teki-paki-toaplan-2), and [Shmups Wiki: Battle Garegga](https://shmups.wiki/library/Battle_Garegga).
