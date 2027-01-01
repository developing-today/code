# Sammy Atomiswave (2003–2009) Arcade Hardware Architecture — Hitachi SH-4 / PowerVR2 / Yamaha AICA Lineage vs. Sega NAOMI, NAOMI 2 & Dreamcast, JAMMA + Dual Expansion Slots, 15 kHz / 31 kHz Video, ROM Cartridges vs. GD-ROM, `Megavolt85` Dreamcast Conversions, and Flycast/MAME Preservation for ROC Arcade

- **Status**: Active Research Note (Lane 1 — Games & Engines, `b224`, `r2` deep dive)
- **Date**: 2026-12-31
- **Repository Scope**: `developing-today/code` (`doc/living/research-catalog/games-and-engines/`, `Refs #20785`, `Refs #28437`)
- **Primary Sources**:
  - Atomiswave Hardware Reference (PCB chip counts, revisions, JAMMA pinout & DIP switches): https://atomiswave.info/hardware/
  - The Dreamcast Junkyard — _Expanding the Dreamcast Collection, Part 4_ (Sammy promotional flyer specs & Dreamcast lineage): https://www.thedreamcastjunkyard.co.uk/2016/08/expanding-the-dreamcast-collection-part-4.html
  - Dreamcast Today — _Metal Slug 6 Finds a Home on Dreamcast_ (`Megavolt85` ODE conversions & GD-ROM timing failure): https://dreamcasttoday.wordpress.com/2020/11/07/metal-slug-6-finds-a-home-on-dreamcast/
  - Emulation General Wiki — _Dreamcast emulators_ (Flycast standalone vs. libretro & MAME status): https://emulation.gametechwiki.com/index.php/Dreamcast_emulators
  - NamuWiki — _NAOMI_ (Sega NAOMI / NAOMI 2 hardware lineage & Atomiswave-to-NAOMI conversions): https://en.namu.wiki/w/NAOMI

---

## 1. Executive Summary & Architectural Significance

The **Sammy Atomiswave** (2003–2009) is a cost-engineered, cartridge-based arcade system board built on Sega's **Dreamcast / NAOMI** silicon lineage (Hitachi **SH-4 / SH7091** CPU, **PowerVR2** tile-based deferred renderer, and **Yamaha AICA** sound processor). Rather than expanding NAOMI's higher-cost JVS + GD-ROM + expanded-RAM architecture, Sammy deliberately targeted the global JAMMA cabinet aftermarket: native **JAMMA edge connectivity** (eliminating JVS I/O converter boards for standard 2-player 5-button cabinets), **top-loading interchangeable ROM cartridges** (up to 128 MB) with zero optical moving parts, **two modular top expansion slots** for specialized I/O (lightgun, driving, 4-player, serial/network), and a hardware **DIP-switch 15 kHz / 31 kHz video toggle**.

Crucially for preservation and ROC Arcade (`#28437`) architecture, PCB-level hardware inspection documented by MAME and Flycast proves that Atomiswave uses the **exact Dreamcast memory split (16 MiB Main RAM / 8 MiB VRAM / 2 MiB Sound RAM)**—contradicting early Sammy marketing flyers that claimed NAOMI-class 16 MB VRAM / 8 MB Sound RAM. That silicon and memory-map parity directly enabled **`Megavolt85`'s 2020+ hardware conversions** of Atomiswave titles (_Metal Slug 6_, _Dolphin Blue_, _The Rumble Fish_) to run natively on stock Dreamcast consoles equipped with solid-state optical drive emulators (GDEMU / Terraonion MODE), as well as bidirectional preservation across **NAOMI netboot/flashcard conversions**, **Flycast**, and **MAME**.

For ROC Arcade, the Atomiswave offers a textbook case study in **modular I/O boundaries, solid-state ROM cartridge ergonomics, dual-scan video contract switches, and hardware-parity portability** across arcade and consumer form factors.

---

## 2. Core Silicon, PCB Revisions & The Memory-Split Discrepancy

### 2.1 Verified Hardware Architecture (PCB & MAME/Flycast Reference)

According to [atomiswave.info/hardware/](https://atomiswave.info/hardware/) and MAME/Flycast board documentation:

- **Main CPU**: **Hitachi SH-4 / SH7091** (`HD6417091RA` package markings documented in MAME) clocked at **200 MHz** (360 MIPS / 1.4 GFLOPS).
- **Graphics Processor**: **PowerVR2** (Dreamcast-family tile-based deferred renderer / TBDR).
- **Sound Subsystem**: **Yamaha AICA** (64 hardware channels, 44.1 kHz 16-bit PCM/ADPCM, integrated ARM7 sound CPU), paired with a **Burr-Brown `PCM1725U`** stereo DAC and **Toshiba `TA8210AH`** stereo audio amplifier.
- **Verified Memory Map (Actual PCB ICs)**:
  - **Main RAM**: **16 MiB** implemented via **2× NEC `µPD4564323`** (64 Mbit SDRAM each).
  - **Video RAM (VRAM)**: **8 MiB** + **Sound RAM**: **2 MiB** (total **10 MiB** across **5× NEC `µPD4516161`** 16 Mbit SDRAM ICs).
- **BIOS Flash & Battery-Backed Save RAM**:
  - **BIOS Flash**: **128 KiB** (`Macronix 29L001MC-10`) on the original **Sammy `AM3AGA-04`** PCB (marked 2002); expanded to **512 KiB** on the later **Sega `837-14624R`** board revision.
  - **Backup SRAM**: **128 KiB** battery-backed static RAM (`BS62LV1023TC-70`) for cabinet settings, book-keeping, and high scores.
- **Custom Gate Arrays & Glue Logic**:
  - **Sega custom ASICs**: `315-6267`, `315-6232`, and `315-6258`.
  - **Sammy ROMEO gate arrays**: **`AX0201A01`** (rebadged **Fujitsu `MBCG61723P-102`**), handling cartridge ROM bus interface, banking, and board-level I/O routing.

### 2.2 Cross-Source Conflict: Sammy Promotional Flyers vs. Verified PCB Silicon

A persistent documentation conflict exists across secondary retro-gaming references and must be explicitly tracked in ROC Arcade catalogs:

| Specification        | Early Sammy Promotional Flyer ([Dreamcast Junkyard](https://www.thedreamcastjunkyard.co.uk/2016/08/expanding-the-dreamcast-collection-part-4.html)) | Verified PCB Chip Count ([atomiswave.info](https://atomiswave.info/hardware/) / MAME / Flycast) | Ground-Truth Resolution                         |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| **Main RAM**         | 16 MB                                                                                                                                               | **16 MiB** (2× NEC `µPD4564323`, 64 Mbit)                                                       | Consistent                                      |
| **Video RAM (VRAM)** | 16 MB _(flyer claim)_                                                                                                                               | **8 MiB** (part of 5× NEC `µPD4516161`, 16 Mbit)                                                | **8 MiB** (matches Dreamcast, half of NAOMI)    |
| **Sound RAM**        | 8 MB _(flyer claim)_                                                                                                                                | **2 MiB** (part of 5× NEC `µPD4516161`, 16 Mbit)                                                | **2 MiB** (matches Dreamcast, quarter of NAOMI) |

**Engineering Takeaway**: Marketing flyers routinely copy-pasted NAOMI's VRAM/Sound RAM figures (`16 MB / 8 MB`) onto Atomiswave spec sheets, but physical chip counts and MAME/Flycast memory maps confirm **16 MiB / 8 MiB / 2 MiB**. Any ROC Arcade hardware profile, memory-budget estimator, or compatibility matrix must ground on verified PCB silicon (`16 / 8 / 2 MiB`) rather than promotional PDFs.

---

## 3. Architectural Comparison: Dreamcast vs. Atomiswave vs. Sega NAOMI & NAOMI 2

Comparing the four SH-4 / PowerVR2 siblings clarifies why Atomiswave occupies a unique middle ground between consumer Dreamcast hardware and Sega's higher-end JVS arcade boards ([atomiswave.info](https://atomiswave.info/hardware/), [NamuWiki NAOMI](https://en.namu.wiki/w/NAOMI)):

| Dimension                   | Sega Dreamcast (1998)                 | Sammy Atomiswave (2003)                                     | Sega NAOMI (1998)                                     | Sega NAOMI 2 (2000)                                |
| --------------------------- | ------------------------------------- | ----------------------------------------------------------- | ----------------------------------------------------- | -------------------------------------------------- |
| **CPU**                     | Hitachi SH-4 @ 200 MHz                | Hitachi SH-4 / SH7091 @ 200 MHz                             | Hitachi SH-4 @ 200 MHz                                | Dual Hitachi SH-4 @ 200 MHz                        |
| **GPU**                     | PowerVR2 @ 100 MHz                    | PowerVR2 (Dreamcast-family TBDR)                            | PowerVR2 CLX2 @ 133 MHz                               | Dual PowerVR2 CLX2 @ 200 MHz + Videologic Elan T&L |
| **Main / VRAM / Sound RAM** | 16 MiB / 8 MiB / 2 MiB                | **16 MiB / 8 MiB / 2 MiB**                                  | 32 MiB / 16 MiB / 8 MiB                               | 32 MiB / 64 MB / 8 MiB                             |
| **Media Format**            | Optical GD-ROM (1.2 GB)               | **ROM Cartridge (up to 128 MB)**                            | ROM Cartridge or GD-ROM (+ DIMM board)                | ROM Cartridge or GD-ROM (+ DIMM board)             |
| **Cabinet Interface**       | Consumer controller ports             | **Native JAMMA + 2× expansion slots**                       | JVS (requires JVS-to-JAMMA I/O board for legacy cabs) | JVS (requires JVS-to-JAMMA I/O board)              |
| **Video Output**            | 15 kHz RGB / 31 kHz VGA (via VGA box) | **DIP-switched 15 kHz JAMMA RGB / 31 kHz 15-pin VGA `VDO`** | DIP-switched 15 kHz / 31 kHz VGA                      | DIP-switched 15 kHz / 31 kHz VGA                   |

### Why Atomiswave Won Mid-2000s Operator Economics

1. **Zero JVS Tax for Standard Cabinets**: NAOMI required an external JVS I/O converter board and separate power/harnessing to drop into existing JAMMA cabinets. Atomiswave routed **2-player coin, start, D-pad, and 5 action buttons directly over the JAMMA edge connector** (plus a front-panel speaker volume pot).
2. **Solid-State Reliability**: Replacing GD-ROM optical drives and DIMM RAM boards with top-loading solid-state **ROM cartridges (up to 128 MB)** eliminated laser wear, disc load stalls, and DIMM battery/PIC security headaches, echoing the operator ergonomics of Neo Geo MVS—compare with Capcom's volatile SIMM decryption architecture in [Capcom CPS-3 Architecture](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md) and Cave's NAND-flash SH-3 board in [Cave CV1000 Hardware](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md).
3. **Pay-Only-For-What-You-Need Expansion**: Instead of bloating the base motherboard for niche cabinets, Sammy exposed **two top expansion slots** for optional add-in cards (serial/network link, 4-player harnesses, lightgun I/O, and driving-cabinet analog/force-feedback interfaces).

---

## 4. Video Modes, JAMMA I/O & Hardware Configuration Contracts

Atomiswave encodes cabinet integration as simple, inspectable hardware contracts ([atomiswave.info/hardware/](https://atomiswave.info/hardware/)):

- **Dual-Scan Video Output (`15 kHz` vs. `31 kHz`)**:
  - **DIP Switch 1** selects between **15 kHz standard-resolution RGB** (over the JAMMA edge connector for classic arcade CRTs) and **31 kHz progressive VGA** (output on the front **15-pin VGA `VDO` connector** with **composite sync on pin 13**).
  - **DIP Switch 2** switches between normal **game boot** and the built-in **system configuration/test menu**.
- **Button Mapping Beyond Legacy JAMMA**: Classic JAMMA defines 3 buttons per player (Neo Geo MVS stretched to 4); Atomiswave maps **5 buttons per player** directly onto the JAMMA edge (with buttons 4 and 5 wired to unused/ground-adjacent JAMMA pins), enabling 5-button fighters (_Guilty Gear X Ver. 1.5_, _The King of Fighters XI_, _The Rumble Fish_) without a separate kick harness.
- **Cabinet Latency & Appliance Alignment**: Native 31 kHz progressive output and zero optical streaming latency make Atomiswave titles unusually sensitive to modern display pipeline overhead; see [Arcade Input-to-Photon Latency Budget](./arcade-input-to-photon-latency-budget-for-roc-arcade.md) and [Batocera Linux v43/v44 Cabinet Appliance Architecture](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md) for how modern Wayland/KMS and lightgun stacks preserve sub-frame response.

---

## 5. Cross-Platform Preservation: NAOMI Conversions, `Megavolt85` Dreamcast Ports & Emulation

### 5.1 Atomiswave-to-NAOMI Conversions (ArcadeModBios / Darksoft)

Because NAOMI is a strict RAM superset (`32 / 16 / 8 MiB` vs. `16 / 8 / 2 MiB`) sharing the SH-4 + PowerVR2 + AICA triad, preservationists (**ArcadeModBios / Darksoft**) converted **20+ Atomiswave titles**—including the unreleased _Sushi Bar_—to boot directly on **Sega NAOMI netboot and flashcard setups** ([NamuWiki NAOMI](https://en.namu.wiki/w/NAOMI)). This allows operators with a single NAOMI netboot/NetDIMM rig to preserve both NAOMI and Atomiswave libraries without hunting down aging Sammy motherboards.

### 5.2 `Megavolt85` Dreamcast Hardware Conversions (2020+) & The Optical Latency Cliff

Starting in **2020**, developer **`Megavolt85`** leveraged the verified `16 / 8 / 2 MiB` memory-map parity between Atomiswave and Sega Dreamcast to port Atomiswave cartridge ROMs (_Metal Slug 6_, _Dolphin Blue_, _The Rumble Fish_, and others) to run **natively on unmodified retail Dreamcast hardware** ([Dreamcast Today](https://dreamcasttoday.wordpress.com/2020/11/07/metal-slug-6-finds-a-home-on-dreamcast/)).

**Critical Storage-Latency Constraint**: Atomiswave games assume near-instantaneous, random-access solid-state **ROM cartridge reads**. When `Megavolt85` conversions are burned to optical discs and run on a stock Dreamcast GD-ROM drive, optical seek and transfer latencies cause games to **crash or hang at the license screen**. Running these conversions reliably on real Dreamcast hardware therefore requires a **solid-state Optical Drive Emulator (ODE)** such as **GDEMU** or **Terraonion MODE**, which restores low-latency random reads from SD/SSD storage.

### 5.3 Emulation Landscape: Flycast vs. MAME

According to [Emulation General Wiki — Dreamcast emulators](https://emulation.gametechwiki.com/index.php/Dreamcast_emulators):

- **Flycast (Standalone & libretro)**: Primary high-performance, HLE/LLE-hybrid emulator for Dreamcast, NAOMI, NAOMI 2, and Atomiswave. Importantly, **standalone Flycast** exposes full **GGPO rollback netplay** and arcade-specific features that diverge from the **libretro core** due to libretro API constraints—a critical distinction for ROC Arcade's netplay and frontend integration strategy. Compare also with deterministic TAS/Waterbox Dreamcast workflows in [BizHawk Dreamcast Waterbox Determinism](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md) and arcade-derivative mainline emulator unification in [Dolphin Triforce Arcade Mainline](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md).
- **MAME**: Authoritative hardware-documentation and preservation reference for Atomiswave PCB revisions (`AM3AGA-04` vs. `837-14624R`), ROM dumps, BIOS hashes, and I/O gate-array (`AX0201A01`) behavior, even where Flycast leads in full-speed playability and Vulkan/OpenGL shader fidelity.

---

## 6. Actionable Architecture & Catalog Lessons for ROC Arcade (`#28437`)

1. **Enforce PCB-Verified Hardware Profiles Over Marketing Specs**: Add an explicit `spec_provenance` / `known_discrepancies` field to ROC Arcade hardware-platform schema entries so marketing-flyer myths (like Atomiswave's phantom `16 MB VRAM / 8 MB Sound RAM`) are explicitly documented alongside verified MAME/PCB chip counts (`16 / 8 / 2 MiB`).
2. **Model Modular I/O Expansion Slots Explicitly**: Atomiswave's split between a **universal JAMMA 5-button baseline** and **optional expansion-slot peripherals** (lightgun, driving, 4-player, network) maps cleanly to ROC Arcade's controller-capability manifest: declare a mandatory baseline input contract plus typed optional peripheral descriptors rather than monolithic per-game button maps.
3. **Encode Media-Latency Assumptions in Preservation Metadata**: Flag cartridge-to-ODE portability constraints (like `Megavolt85`'s requirement for solid-state ODEs over optical GD-ROM) as a first-class `storage_latency_class` attribute (`rom_cartridge_instant`, `solid_state_ode`, `optical_streaming`) so preservation guides warn users before testing on optical media.
4. **Separate Standalone vs. Libretro Core Capabilities in Emulator Matrices**: Document standalone **Flycast** (GGPO netplay, direct arcade I/O) separately from **Flycast libretro** in ROC Arcade's runtime selector so users targeting competitive rollback netplay or lightgun cabinets are routed to standalone Flycast rather than silently degraded by libretro API limits.
5. **Track Dual-Scan Video Modes (`15 kHz` / `31 kHz`)**: Capture native 15 kHz CRT vs. 31 kHz VGA `VDO` support (plus composite-sync pinout notes) in ROC Arcade's display-profile catalog to guide both CRT SwitchRes and modern high-refresh OLED/LCD cabinet builds.

---

## 7. Related Catalog Entries

- [Capcom CPS-3 Arcade Hardware Architecture](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
- [Cave CV1000 SH-3 Danmaku Arcade Hardware](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)
- [Data East DECO32 Arcade Hardware Architecture](./data-east-deco32-arcade-hardware-architecture-deco156-encrypted-arm-708mhz-de99-ace-alpha-blender-577hz-jul-nov-2026-mister-fpga-ddr3-sprite-split-and-roc-arcade-lessons-2026.md)
- [Dolphin 2603–2609 Triforce Arcade Mainline](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
- [BizHawk 2.10–2.11.1 Dreamcast Waterbox Determinism](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md)
- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
- [Batocera Linux v43/v44 Cabinet Appliance Architecture](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
