# Irem M72 and M92 Arcade Hardware Architecture (1987–1994): NEC V30/V33/V35, GA20–GA23 ASICs, `55.017606 Hz` vs. `60.012477 Hz` Timing, MiSTer/Analogue FPGA Cores, and ROC Arcade Catalog (`#28437`) Lessons

- **Catalog lane**: Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Tracking issues**: Refs #20785, Refs #28437
- **Last verified**: 2026-12-29
- **Primary targets**: ROC Arcade Catalog (`#28437`, `doc/roc-arcade-program/`), deterministic shmup/run-and-gun frame pacing, raster-line scroll contracts, and FPGA/bare-metal latency targets

## 1. Executive Summary

Irem's **M72** (1987–1990) and **M92** (1991–1994) arcade system boards defined late-1980s and early-1990s horizontal shoot-'em-ups and run-and-gun action games—spanning _R-Type_, _R-Type II_, _Dragon Breed_, _Air Duel_, and _Hammerin' Harry_ on M72, and _R-Type Leo_, _In the Hunt_, _Undercover Cops_, _Ninja Baseball Bat Man_, _Mystic Riders_, and _GunForce II / Geostorm_ (the direct creative and mechanical predecessor to Nazca's _Metal Slug_ on Neo Geo) on M92 ([MAME `0.289` `dbreedjm72`](https://data.spludlow.co.uk/mame/machine/dbreedjm72), [MAME `0.289` `rtypeleo`](https://data.spludlow.co.uk/mame/machine/rtypeleo), [MiSTer `Arcade-IremM92_MiSTer`](https://github.com/MiSTer-devel/Arcade-IremM92_MiSTer)).

Unlike contemporaries built around Motorola 68000 (Sega System 16, Capcom CPS-1/CPS-2, SNK Neo Geo), Irem standardized on **NEC V-series x86-compatible CPUs** (**V30** on M72; **V33 + V35** on M92) paired with custom Irem video/audio ASICs (**GA20–GA23** on M92), per-line raster scrolling, and—crucially for preservation and ROC Arcade Catalog (`#28437`) design—a sharp generational shift in display timing from M72's non-standard **`55.017606 Hz`** (`384×256`) to M92's standard-adjacent **`60.012477 Hz`** (`320×240`).

## 2. Hardware Architecture Comparison: Irem M72 vs. Irem M92

| Subsystem             | Irem M72 (1987–1990; incl. M81/M82/M84/M85)                                            | Irem M92 (1991–1994; incl. M90/M97 variants)                                                                                                    |
| --------------------- | -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| **Main CPU**          | **NEC V30** @ `8.000 MHz` (M84 variants also used V35)                                 | **NEC V33** @ `9.000 MHz`                                                                                                                       |
| **Sound CPU**         | **Zilog Z80** @ `3.579545 MHz`                                                         | **NEC V35** @ `14.318181 MHz` (with per-game Irem opcode decryption tables)                                                                     |
| **Protection / MCU**  | **Intel 8751** @ `8.000 MHz` (masked internal ROM; decapped in MAME)                   | Per-game encrypted V35 sound CPU opcodes + PAL/PLD address decoding                                                                             |
| **FM + PCM Audio**    | **Yamaha YM2151 OPM** (`3.579545 MHz`) + 8-bit R-2R sample DAC                         | **Yamaha YM2151 OPM** (`3.579545 MHz`) + **Irem GA20** 4-channel PCM (`3.579545 MHz`)                                                           |
| **Video ASICs**       | Custom tilemap/sprite logic with per-line raster scroll & sprite priority              | **GA21** (sprite DMA) + **GA22** (sprites) + **GA23** (3 independent tile layers)                                                               |
| **Active Resolution** | **`384×256`** (horizontal 0° or vertical/TATE 270°, e.g., _Air Duel_)                  | **`320×240`** (4:3; horizontal or TATE, e.g., _Lethal Thunder_)                                                                                 |
| **Raster Timing**     | **`55.017606 Hz`** (`8.000 MHz` pixclock, `htotal=512`, `vtotal=284`)                  | **`60.012477 Hz`** (`6.666666 MHz` pixclock, `424×262`)                                                                                         |
| **Color Depth**       | 15-bit RGB palette RAM                                                                 | 15-bit RGB (32,768 colors, 2,048 active palette entries)                                                                                        |
| **Players / Inputs**  | 2 players (up to trackball on _Pound For Pound_)                                       | Up to 4 players (_Undercover Cops_, _Ninja Baseball Bat Man_, _Hook_), up to 6 buttons (_Superior Soldiers_)                                    |
| **Signature Games**   | _R-Type_, _R-Type II_, _Battle Chopper_, _Dragon Breed_, _Air Duel_, _Hammerin' Harry_ | _R-Type Leo_, _In the Hunt_, _GunForce_, _GunForce II / Geostorm_, _Undercover Cops_, _Ninja Baseball Bat Man_, _Mystic Riders_, _Blade Master_ |

Sources: [MAME `0.289` `dbreedjm72`](https://data.spludlow.co.uk/mame/machine/dbreedjm72), [MAME `0.289` `airduelm72`](https://data.spludlow.co.uk/mame/machine/airduelm72), [MAME `0.289` `uccops`](https://data.spludlow.co.uk/mame/machine/uccops), [MAME `0.289` `nbbatman`](https://data.spludlow.co.uk/mame/machine/nbbatman), [OpenGateware `arcade-irem_m92`](https://github.com/opengateware/arcade-irem_m92), and [`m92-pi`](https://alessioscand.github.io/m92-pi/).

## 3. Architectural Innovations, Failure Modes & Preservation Challenges

### 3.1 `55.017606 Hz` vs. `60.012477 Hz` Refresh Rate & CRT/Modern Display Pacing

- **M72's `55.017606 Hz` (`htotal=512`, `vtotal=284`)** is one of the most notorious non-standard arcade refresh rates. Running M72 games locked to a fixed 60 Hz LCD without VRR/FreeSync either speeds up gameplay and audio pitch by **+9.06%** (breaking _R-Type_'s finely tuned bullet patterns and YM2151 tuning) or injects ~5 duplicate frames per second of visible judder.
- **M92's `60.012477 Hz` (`424×262`)** solved this for 1990s CRT monitors and modern 60 Hz displays alike—within `0.02%` of nominal 60 Hz—while shrinking active pixels from `384×256` to `320×240` to afford three rich GA23 tile layers and massive GA22 sprite density.

### 3.2 Protection MCUs, Encrypted Sound Opcodes & Preservation

- **M72 Intel 8751 MCU**: Multiple M72 titles offload collision, sprite tables, or gameplay logic to an internal-ROM Intel 8751 microcontroller. For decades MAME relied on high-level simulation until physical decapping recovered exact dumps (e.g., `gallopm72` MCU decapped and added in [MAME 0.269](https://www.emu-france.com/news/81296-multi-mame-v0-269/)).
- **M92 V35 Opcode Encryption**: Rather than using a suicide battery like Capcom CPS-2/CPS-3, Irem encrypted the NEC V35 sound CPU's opcode stream with per-game substitution tables—preserving PCB longevity across 30+ years while requiring per-game decryption tables in emulators and FPGA cores.

### 3.3 Hardware Slowdown, Multi-Board Unification & Modern FPGA / Bare-Metal Targets

- **Intentional vs. bus-contention slowdown**: M92 titles like _In the Hunt_ and _GunForce II_ push the 9 MHz V33 and GA21/GA22 sprite DMA hard enough to produce signature slowdown during dense explosions (the same aesthetic later carried into _Metal Slug_). Overclocking the V33 (e.g., `m92-pi`'s optional 20 MHz turbo mode) eliminates slowdown but alters intended dodge timing.
- **Modern FPGA cores (2025–2026)**:
  - **MiSTer FPGA**: [`MiSTer-devel/Arcade-IremM72_MiSTer`](https://github.com/MiSTer-devel/Arcade-IremM72_MiSTer) and [`RodimusFVC/Arcade-IremM72_MiSTer`](https://github.com/RodimusFVC/Arcade-IremM72_MiSTer) unify 5 boards (`M72`, `M81`, `M82`, `M84`, `M85`) in one core with i8751 MCU, per-line raster scroll, and 180° flip; [`MiSTer-devel/Arcade-IremM92_MiSTer`](https://github.com/MiSTer-devel/Arcade-IremM92_MiSTer) (built by Martin Donlon using Robert Peip's `v30mz` CPU core and Jotego's YM2151) covers the full M92 library with MRA cheat support.
  - **Portable FPGA**: [`opengateware/arcade-irem_m92`](https://github.com/opengateware/arcade-irem_m92) targets Analogue Pocket; [`yankaihero/gamebub-m72`](https://github.com/yankaihero/gamebub-m72) ports the M72 core to the AMD/Xilinx FPGA Game Bub Rev 4 handheld.
- **Bare-metal scanline beam racing (`m92-pi`)**: [`alessioscand/m92-pi`](https://alessioscand.github.io/m92-pi/) runs M90/M92/M97 bare-metal on Raspberry Pi 3/4, dedicating Core 0 to V33/V35/YM2151/GA20 and Core 1 to GA21/GA22/GA23 **scanline beam racing**—pushing each scanline to HDMI in sync with display refresh to shave **~15.1 ms** off double-buffered input-to-photon latency (`44.9 ms` double-buffered vs. beam-raced presentation).

## 4. Cross-Platform, Wasm & ROC Arcade Catalog (`#28437`) Design Lessons

1. **Decouple simulation tick from host monitor refresh (the `55.017 Hz` lesson)**: Never hard-assume 60.000 Hz in ROC Arcade Catalog (`#28437`) game hosts. Express every catalog game's deterministic step interval as a rational/fixed-point period (`1/60`, `1/55.0176`, etc.) with accumulator-based stepping and VRR-friendly presentation so browser Wasm, Android 90/120 Hz screens, and 60 Hz cabinets all preserve identical bullet patterns and audio tempo.
2. **Expose a declarative 3-layer tile + per-line raster-scroll contract (the M72/GA23 lesson)**: _R-Type_'s organic cavern waves, _In the Hunt_'s underwater distortion, and _R-Type Leo_'s multi-plane parallax all stem from 2–3 hardware tile layers plus a per-scanline horizontal/vertical scroll table. Adding a small, pure-data `ScanlineScrollTable` (`List { x : I16, y : I16 }`) to the ROC Arcade renderer contract unlocks authentic 16-bit shmup visual polish in pure functional Roc without custom per-game shaders.
3. **Explicit sprite-DMA budget & deliberate slowdown telemetry (the GA21/GA22 lesson)**: Define explicit per-frame sprite-count and pixel-overdraw budgets in `doc/roc-arcade-program/` rather than letting unbounded particle bursts silently drop frames on low-end Android or Wasm canvas targets.
4. **Low-latency input-to-present path**: `m92-pi`'s 15.1 ms latency reduction highlights how double-buffering + OS compositor queuing hurts shmup responsiveness; ROC Arcade native/desktop hosts should target single-frame FIFO / mailbox swapchains with 1 ms USB polling where available.

## 5. Related Catalog Articles

- [Capcom CPS-3 Arcade Hardware Architecture: SH-2, SIMM Suicide Decryption, `59.599 Hz` Timing, Jotego `jtcps3` MiSTer FPGA, and ROC Arcade Lessons](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
- [Cave CV1000 SH-3 Danmaku Arcade Hardware: EP1C12 FPGA Blitter, CPU Slowdown, `60.018 Hz` Timing, NAND Bad Blocks, and ROC Arcade Lessons](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)
- [Neo Geo MVS/AES and Capcom CPS-1/CPS-2 Arcade Hardware Architecture](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
- [Neo Geo Fix Layer and CPS Sprite Budget Contracts for ROC Arcade](./neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade.md)
- [MiSTer FPGA vs. Software Emulation: Arcade Latency and Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
- [SuperStation One and MiSTer Pi (2026): Cyclone V FPGA Hardware Cost Curve and Dual-Output Arcade](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md)
- [ScummVM MetaEngine Detection and Event Recorder Patterns for ROC Arcade Catalog](./scummvm-metaengine-detection-and-event-recorder-patterns-for-roc-arcade-catalog-2026.md)

## 6. Primary Sources

- MAME `0.289` Irem M72 machine specs (`dbreedjm72` / `airduelm72`) — [data.spludlow.co.uk/mame/machine/dbreedjm72](https://data.spludlow.co.uk/mame/machine/dbreedjm72) and [airduelm72](https://data.spludlow.co.uk/mame/machine/airduelm72)
- MAME `0.289` Irem M92 machine specs (`uccops` / `rtypeleo` / `nbbatman`) — [data.spludlow.co.uk/mame/machine/rtypeleo](https://data.spludlow.co.uk/mame/machine/rtypeleo), [uccops](https://data.spludlow.co.uk/mame/machine/uccops), and [nbbatman](https://data.spludlow.co.uk/mame/machine/nbbatman)
- MAME `0.269` release notes (`gallopm72` Intel 8751 MCU decap) — [emu-france.com/news/81296-multi-mame-v0-269](https://www.emu-france.com/news/81296-multi-mame-v0-269/)
- MiSTer FPGA Irem M72 & M92 cores — [MiSTer-devel/Arcade-IremM72_MiSTer](https://github.com/MiSTer-devel/Arcade-IremM72_MiSTer), [RodimusFVC/Arcade-IremM72_MiSTer](https://github.com/RodimusFVC/Arcade-IremM72_MiSTer), and [MiSTer-devel/Arcade-IremM92_MiSTer](https://github.com/MiSTer-devel/Arcade-IremM92_MiSTer)
- OpenGateware Analogue Pocket Irem M92 IP Core — [github.com/opengateware/arcade-irem_m92](https://github.com/opengateware/arcade-irem_m92)
- Game Bub Rev 4 AMD/Xilinx FPGA M72 port — [github.com/yankaihero/gamebub-m72](https://github.com/yankaihero/gamebub-m72)
- `m92-pi` bare-metal Raspberry Pi M90/M92 beam-racing emulator — [alessioscand.github.io/m92-pi](https://alessioscand.github.io/m92-pi/)

## Living Roc Host ABI Cross-Reference

Deterministic ROC Arcade cartridges and frame-pacing host loops under `pkgs/id/` (informed by Irem M72/M92 hardware timing) run over host platforms implementing the living Roc host ABI contracts audited at `44532836d5e3`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
