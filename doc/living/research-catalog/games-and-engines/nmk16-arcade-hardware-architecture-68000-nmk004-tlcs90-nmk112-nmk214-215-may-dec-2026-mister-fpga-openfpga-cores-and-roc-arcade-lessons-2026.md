# NMK16 / UPL Arcade Hardware (`68000`, `NMK004` TLCS-90, `NMK112`, `NMK214`/`NMK215`) — May–Dec 2026 MiSTer FPGA & Analogue Pocket Cores and ROC Arcade Lessons

- **Catalog Lane**: `games-and-engines` (Research Library Lane 1)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Semi-annual (next refresh: `2027-06-30`)
- **Tracking**: `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **Primary Targets**: `doc/roc-arcade-program/` (runtime-mode multi-board hardware families, PROM-driven scanline interrupts & `57 Hz` timing, clean-room MAME Lua oracle + Verilator verification, zero-copyright ROM streaming via `.mra`, Analogue Pocket openFPGA vs. MiSTer FPGA dual-track parity)

---

## 1. Executive Summary

Between **1989 and 1997**, **NMK (Nihon Maicom Kaihatsu)** built a modular Motorola `68000`-based arcade board family—commonly cataloged as **NMK16** or **UPL/NMK hardware**—that powered a sprawling lineage of vertical and horizontal shoot-'em-ups, action platformers, and fighters published by UPL, Tecmo, Banpresto, Atlus, Comad, and Afega (_Task Force Harrier_, _U.S. AAF Mustang_, _Bio-ship Paladin_, _Black Heart_, _Thunder Dragon_ 1 & 2, _Acrobat Mission_, _Super Spacefortress Macross_ & _Macross II_, _GunNail_, _Saboten Bombers_, _Bombjack Twin_, _Power Instinct_, _Rapid Hero_, and Afega's _Red Hawk_ / _Guardian Storm_ derivatives). MAME groups **101 romsets** under `src/mame/nmk/nmk16.cpp` (97 working, 4 `MACHINE_NOT_WORKING`).

Two major **2026 FPGA preservation milestones** turned NMK16 from an emulation-only curiosity into a thoroughly documented hardware reference:

1. **Coin-Op Collection NMK16 Reference Core (May 2026)**: Released on May 23–24, 2026 for both **Analogue Pocket (openFPGA)** and **MiSTer FPGA**, starting with _Super Spacefortress Macross_ (1992) as the platform's reference implementation verified directly against an original _Macross_ PCB—including its `82S123` `32×8` priority-compositor PROM, 16-bit palette RAM (4 bits/channel + shared intensity bit expanded to 8-bit RGB), custom tile/sprite chipset, and protection path ([Coin-Op Collection Patreon, May 23, 2026](https://www.patreon.com/atrac17/posts/coin-op-presents-159070988)).
2. **`kuzearcade/Arcade-NMK16_MiSTer` & `MiSTer-devel` Adoption (Sep–Dec 2026)**: An open-source (`GPL-3.0-or-later`), Claude-assisted SystemVerilog implementation covering **all 97 MAME-working sets** across **4 Cyclone V bitstreams** (`NMK16_Macross2`, `NMK16_Gunnail`, `NMK16_Raphero`, `NMK16_Afega`), every one loaded, coined up, and hardware-captured on a DE10-Nano. On **December 3, 2026** (`v2026-12-03` / `v2026-12-03.1`), the project began formal **`MiSTer-devel` adoption**, adopting `[MD]` naming (`NMK16_<family> [MD]`, `Arcade-NMK16_<family>MD_<date>.rbf`, `<game> [MD].mra`) so it coexists cleanly without colliding with Coin-Op Collection's `.mra` files ([`kuzearcade/Arcade-NMK16_MiSTer`](https://github.com/kuzearcade/Arcade-NMK16_MiSTer); [r/MiSTerFPGA release thread, Sep 19, 2026](https://www.reddit.com/r/MiSTerFPGA/comments/1wkwjcj/nmk16_core_released/)).

For the **ROC Arcade Program**, NMK16 is a textbook case study in **parameterized family-level hardware reuse** (four bitstreams handling 97 games via runtime board-mode switches), **ROM-streamed timing PROMs** (eliminating compiled-in copyrighted tables), and **automated MAME-Lua-to-Verilator lockstep verification**.

---

## 2. Hardware Architecture & Family Variants

Rather than a single fixed PCB, NMK16 evolved across **four distinct hardware subfamilies** (plus licensed/bootleg derivatives from Comad, Afega, and Seibu-sound clones) sharing a common 68000 bus, tilemap/sprite architecture, and PROM-driven scanline interrupt generator:

| Subsystem                     | `NMK16_Gunnail` (Classic NMK004 + Derivatives)                                                                                                                                                                                                  | `NMK16_Macross2` (Z80 + NMK112 Hi-Res / 320px)                                                                           | `NMK16_Raphero` (Bare TLCS-90)                | `NMK16_Afega` (Afega Derivatives)                                                                                              |
| :---------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------- |
| **Main CPU**                  | Motorola `MC68000` (standard clocks)                                                                                                                                                                                                            | Motorola `MC68000`                                                                                                       | Motorola `MC68000` at **`14 MHz`**            | Motorola `MC68000` at **`12 MHz`** (address-scrambled program ROM decoded per fetch)                                           |
| **Sound CPU**                 | **`NMK004`** (Toshiba `TMP90840` TLCS-90 MCU w/ internal ROM); or `Z80` (_Task Force Harrier_, Comad, Seibu bootlegs); or none (68000-driven OKIs on _Bombjack Twin_)                                                                           | `Z80` (`6 MHz` on _Macross II_; bootleg variants w/o YM2203 or 68000-driven OKI)                                         | Bare Toshiba **`TMP90841` TLCS-90** sound CPU | `Z80`                                                                                                                          |
| **Audio Chips**               | `YM2203` (OPN: 3 FM + 3 SSG) + `2× OKIM6295` ADPCM (Seibu bootlegs swap to `YM3812` + `OKI`; Comad uses single `OKI`)                                                                                                                           | `YM2203` + `2× OKIM6295` with **`NMK112`** sample banking                                                                | `YM2203` + `2× OKIM6295`                      | `YM2151` (OPM) + single or twin `OKIM6295`                                                                                     |
| **Video / Resolution**        | Low-res **`256×224`** (_Macross_, _Mustang_, _Black Heart_, _Thunder Dragon_), hi-res **`384×224`** w/ per-line scroll (_GunNail_), or `256×240` (_Many Block_); `82S123` `32×8` priority PROM + 16-bit palette RAM (4 bits/ch + intensity bit) | Hi-res **`384×224`** (_Macross II_, _Thunder Dragon 2_) & **`320×224`** (_Power Instinct_) as runtime modes              | Hi-res **`384×224`**                          | Low/hi-res + **8bpp background layer**                                                                                         |
| **Protection / Custom Logic** | **`NMK-215`/`113`/`110`** protection MCUs + dual **`NMK214`** graphics descramblers; `MC68705R3` on _Task Force Harrier_ bootleg (`tharrierb`)                                                                                                  | **`NMK112`** ADPCM sample banker; bootleg nibble-swapped tiles / vblank-only IRQs                                        | Standard NMK16 video/IRQ customs              | Per-fetch program ROM address descrambling                                                                                     |
| **Representative Games**      | _GunNail_, _Macross_, _Black Heart_, _U.S. AAF Mustang_, _Bio-ship Paladin_, _Thunder Dragon_, _Acrobat Mission_, _Strahl_, _Saboten Bombers_, _Bombjack Twin_, _Task Force Harrier_, _S.S. Mission_, _Air Attack_                              | _Thunder Dragon 2_, _Big Bang_, _Thunder Dragon 3_ (`tdragon3h`), _Macross II_, _Power Instinct_ (_Gouketsuji Ichizoku_) | _Rapid Hero_, _Arcadia_ (`arcadian`)          | _Stagger I / Red Hawk_, _Guardian Storm_, _Bubble 2000_, _Hot Bubble_, _Pop's Pop's_, _Mang-Chi_, _Spectrum 2000_, _Fire Hawk_ |

_Sources: [`kuzearcade/Arcade-NMK16_MiSTer`](https://github.com/kuzearcade/Arcade-NMK16_MiSTer), [MAME `nmk16.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/nmk/nmk16.cpp), [Coin-Op Collection Patreon (May 23, 2026)](https://www.patreon.com/atrac17/posts/coin-op-presents-159070988), [UPL/NMK hardware reference](https://gamicus.fandom.com/wiki/UPL/NMK_hardware)._

### Key Custom Chips & Preservation Milestones (2024–2026)

1. **`NMK004` Sound MCU (Toshiba `TMP90840` TLCS-90)**: Unlike Z80-driven peers, classic NMK16 boards delegated music sequencing, FM register writes (`YM2203`), and dual-`OKIM6295` sample triggers to a Toshiba TLCS-90 microcontroller running a fixed internal boot ROM (`0x0000–0x1FFF`). In **MAME 0.268 (July 31, 2024)**, Sergio Galiano extracted the `NMK004` internal ROM via a new dumping technique (`nmk/nmk004.cpp`, PR #12545), replacing years of HLE workarounds with cycle-authentic MCU execution ([MAME 0.268 Release Notes](https://www.mamedev.org/?p=540)).
2. **PROM-Driven Scanline Interrupts (`nmk_irq.cpp` & `10.bpr`)**: NMK16 boards do not hardcode vertical interrupt timing in discrete counters alone—they feed vertical scanline counts through a small bipolar PROM (such as `10.bpr`, 256 bytes) whose output bits fire VBlank and mid-screen scanline interrupts (including **`~57 Hz`** frame-length timing on original and bootleg PCBs). MAME 0.268 wired `nmk16.cpp` to read the PROM contents directly (PR #12529, #12559, #12562) and fixed the sprite chip clock frequency on hi-res (`384×224`) boards; **MAME 0.286 (February 25, 2026)** further factored `nmk_irq.cpp` into a standalone reusable device shared by `nmk16.cpp` and `ddealer.cpp` ([MAME 0.268](https://www.mamedev.org/?p=540); [MAME 0.286 changelog](https://www.emu-france.com/news/122576-multi-mame-v0-286/)).
3. **`NMK112` Sample Banker**: An NMK custom bank-switching ASIC sitting between the `OKIM6295` ADPCM chips and larger sample ROMs, allowing independent per-channel/region banking beyond the `OKIM6295`'s native 256 KB address space—also reused on Raizing/Toaplan V2 boards (_Battle Garegga_) and supported in both MAME (`nmk112`) and VGMPlay ([VGMPlay updates](https://www.scribd.com/document/794866037/VGMPlay-Updates)).
4. **`NMK214` / `NMK215` Protection & Graphics Descrambling**: Late-era NMK16 titles (_Macross_, _GunNail_, _Saboten Bombers_, _Bombjack Twin_) paired `NMK-215`/`113`/`110` protection MCUs (TLCS-90 class) with dual `NMK214` graphics descramblers to thwart PCB bootleggers. Both Coin-Op Collection (via original _Macross_ PCB verification) and `Arcade-NMK16_MiSTer` (clean-room SystemVerilog under `rtl/nmk214/` and `rtl/tlcs90/`) implement these paths in hardware RTL.

---

## 3. MiSTer FPGA Resource Utilization & Engineering Trade-Offs (2026)

`kuzearcade/Arcade-NMK16_MiSTer` demonstrates how far a single **Cyclone V `5CSEBA6U23I7`** (DE10-Nano / MiSTer Pi / SuperStation One: **41,910 ALMs**, **553 M10K** block RAMs) can be stretched when consolidating 97 games into 4 bitstreams while still meeting static timing closure (`Quartus Prime Lite 17.0`):

| MiSTer Core (`.rbf`) | Logic Utilization (ALMs) | Block RAM (M10K)          | Worst Slack (Setup/Hold) | Notes & Timing Engineering                                                                                             |
| :------------------- | :----------------------- | :------------------------ | :----------------------- | :--------------------------------------------------------------------------------------------------------------------- |
| **`NMK16_Macross2`** | `21,597` (`52%`)         | **`534 / 553`** (`96.6%`) | `+0.254 ns`              | `112 MHz` video clock requires Quartus seed tuning (seed 11; seeds 1/3/5/7 missed by `0.05–0.5 ns`)                    |
| **`NMK16_Gunnail`**  | **`31,539`** (`75%`)     | `525 / 553` (`94.9%`)     | `+0.161 ns`              | Densest core: `NMK004` + `NMK-215` + `NMK214` + Seibu sound + `MC68705R3` + Comad modes                                |
| **`NMK16_Raphero`**  | `25,605` (`61%`)         | `520 / 553` (`94.0%`)     | `+0.242 ns`              | Bare TLCS-90 + `14 MHz` 68000; seed 11 since `2026-10-26` (seed 23 missed by `0.01 ns`)                                |
| **`NMK16_Afega`**    | `23,460` (`56%`)         | `468 / 553` (`84.6%`)     | `+0.217 ns`              | Same `rtl/gunnail/gunnail_core.sv` compiled with `INCLUDE_AFEGA(1)` / `INCLUDE_NMK(0)` to prune NMK004 & YM2203/YM3812 |

_Source: [`kuzearcade/Arcade-NMK16_MiSTer` README (v2026-12-03.1)](https://github.com/kuzearcade/Arcade-NMK16_MiSTer)._

### Notable FPGA Architecture Patterns & Failure Modes Solved

1. **M10K Pressure vs. Feature Budget**: All three main NMK16 cores sit between **94.0% and 96.6% M10K block RAM utilization**. Adding `rmonic79/MiSTer-CRT-Adjust` (H-Size, H-Position, V-Shift, V-Size with PVM/Cabinet modes) and its `96 / 112 MHz` video clocks cost **~1,500 ALMs and 40–60 M10K** per core (requiring extra pipeline registers on `crt_vsize.sv`'s ring RAM for `112 MHz` closure), while the 4-slot SD savestate engine + CPU park monitors + FM register shadows added **~800–1,200 ALMs and 2–5 M10K**. Splitting the 27 Afega sets out via compile-time `INCLUDE_AFEGA(1) / INCLUDE_NMK(0)` parameters kept `NMK16_Gunnail` below the 553-M10K wall.
2. **Zero-Copyright Build Hygiene (`<rom index="1">` & `<rom index="2">`)**: Earlier builds read `10.bpr` V-PROM timing tables via `$readmemh` at synthesis—embedding copyrighted arcade PROM data inside the `.rbf`. Since **September 15, 2026**, each `.mra` streams the board's V-PROM over `ioctl_download` as `<rom index="1">` into `nmk_irq.sv`. Additionally, `<rom index="2">` streams a 1-byte **game ID** ahead of the main ROMs so the core selects the game's exact video timing from the very first loading frame—preventing analog CRT / `direct_video=1` sync drops between the loader and gameplay (`NMK-41`).
3. **SDRAM Bandwidth & Prefetching**: Horizontal tilemap smearing under contention was resolved by running Sorgelig's forked `rtl/sdram.sv` at `96 MHz` with a `prio_mode` arbiter (round-robin / video-first / CPU-first / video-75%), dual-word `dout*_pair` reads, dedicated ROM/OKI caches (`rom_cache1*.sv`, `oki_rom_cache.sv`, `tile_prefetch_byte.sv`), and a standalone `SdramTest.mra` diagnostic bitstream.
4. **MAME-Lua Oracle + Verilator Lockstep Verification**: Every core is validated against MAME as a behavioral oracle (zero MAME code compiled into RTL): MAME Lua tracers dump bus cycles, frames, and RAM state, and Verilator testbenches diff RTL frame-by-frame—catching subtle bugs like `jt6805` microcode (`960,794` instructions validated with zero mismatches for `tharrierb`'s `MC68705R3`) and `YM2203` SSG/FM timing. Because Verilator cannot ingest VHDL, `T80s.vhd` is mechanically translated via GHDL + Yosys into `rtl/third_party_gen/t80/T80s.v` for simulation only while Quartus compiles the original VHDL.
5. **Known Savestate & MiSTer Firmware Caveats**:
   - **Audio state on savestate load**: The 4-slot SD savestate engine captures CPUs, MCUs, RAM, video registers, and FM register shadows, but currently leaves active `OKIM6295` samples silent until retriggered and held FM notes silent until next key-on (`NMK-32`); `tharrierb`'s `MC68705` is excluded from savestates.
   - **`.dip` override trap**: MiSTer firmware loads `config/dips/<mra>.dip` over `.mra` defaults—including the third byte's bit 6 that gates P1/P2 autofire—so users who previously changed DIPs must delete the `.dip` file or reset settings to reveal newly enabled autofire options.
   - **Non-working sets excluded by contract**: 4 of `nmk16.cpp`'s 101 sets remain unshipped because MAME itself marks them `MACHINE_NOT_WORKING` (`powerinsc`, `macrossbl`, `tdragonb2`, `firehawkv`—3 `NO_DUMP` + 1 `BAD_DUMP`), enforced via an automated `GAME`/`GAMEL` parser diff against `releases/`.

---

## 4. Concrete Relevance to Our Projects (`doc/roc-arcade-program/`, `id`, `Super`, `Fleet`)

1. **ROC Arcade Catalog (`#28437`) — Family-Parameterized Runtime Modes**: Just as `Arcade-NMK16_MiSTer` serves **97 games from 4 parameterizable engines** (plus compile-time feature pruning `INCLUDE_AFEGA` vs. `INCLUDE_NMK`), ROC Arcade's shared platform runtime (`doc/roc-arcade-program/`) should separate **per-game declarative manifests** (resolution: `256×224` vs. `320×224` vs. `384×224`, refresh rate: `~57 Hz` vs. `60 Hz`, input map, autofire opt-in, cocktail 180° flip) from reusable engine families rather than proliferating one-off binaries.
2. **Pre-Boot Timing Metadata (`<rom index="2">` Pattern)**: Streaming a 1-byte mode/timing header _before_ asset loading so CRTs and `direct_video=1` displays lock sync once without mode-switch glitches (`NMK-41`) maps directly to ROC Arcade's cabinet launcher and SuperStation One / MiSTer Pi dual-output boot sequence—declare display mode and frame rate in the manifest header before streaming cart/ROM payloads.
3. **Clean-Room Golden-Oracle CI (`MAME Lua → Verilator`)**: `Arcade-NMK16_MiSTer`'s workflow—dumping deterministic bus/frame/audio traces from an oracle, running headless simulation diffs, and asserting manifest completeness (`97 + 4 = 101` romsets) in CI—is directly applicable to **ROC Arcade deterministic replay testing** (verifying Roc game logic across native, Wasm, and Android hosts without visual regressions).
4. **License & Distribution Hygiene (`GPL-3.0-or-later` vs. Zero-Copyright Artifacts)**: Both `Arcade-NMK16_MiSTer` and its upstream dependencies (`fx68k`, `jt12`/`jt49`/`jt6295`/`jt51`/`jtopl`/`jt6805`, `MiSTer-CRT-Adjust`) are `GPL-3.0-or-later`, while `T80` is BSD-style. Keep FPGA bitstreams strictly out-of-process from MIT/Apache-2.0 ROC runtime code, and follow the `<rom index="1">` rule: never embed copyrighted timing PROMs or data tables inside compiled binaries.
5. **Cross-Platform / Wasm / Android Implications**: NMK16's non-60 Hz `~57 Hz` timing and multi-chip audio (`YM2203` + dual `OKIM6295` + `NMK112`) highlight why ROC Arcade's Wasm/Android audio-video sync layer needs **variable-rate audio resampling** (dynamic rate control) or VRR/120 Hz pacing rather than hardcoding `60.000 Hz` `requestAnimationFrame` ticks.

---

## 5. Verification Status & Epistemic Boundaries

- **Verified Facts**: All 4 core names, ALM/M10K/slack figures, 97 working vs. 4 `MACHINE_NOT_WORKING` set counts, `MiSTer-devel` `[MD]` adoption date (`2026-12-03`), `<rom index="1">` / `<rom index="2">` MRA streaming, `jt6805` `960,794`-instruction verification, and MAME `0.268` / `0.286` driver milestones are directly verified from primary repository READMEs and official MAME changelogs.
- **Vendor / Community Claims**: Coin-Op Collection's PCB verification of _Super Spacefortress Macross_ (`82S123` priority PROM, protection path, and custom video set) is reported directly by the core authors on their public Patreon release post; hardware-level oscilloscope measurements for all 97 sets are tracked in `kuzearcade/Arcade-NMK16_MiSTer`'s `docs/hw-bringup.md`.
- **Open Gaps / Future Refresh**: Track final `MiSTer-devel` upstream repository migration completion, Coin-Op Collection's follow-up NMK16 Analogue Pocket releases beyond _Macross_ and _Black Heart_, and any MAME upstream PRs submitted by `kuzearcade` from hardware bring-up findings.

---

## 6. Cross-References & Primary Citations

### Related Research Library Articles

- [Kaneko `Pandora` & `Kaneko 16` (AX System) Arcade Hardware (`VIEW2`, `VU-002`, `57.50 Hz`)](./kaneko-pandora-and-kaneko16-ax-system-arcade-hardware-view2-vu002-575hz-aug-dec-2026-mister-fpga-openfpga-cores-and-roc-arcade-lessons-2026.md)
- [Seta 1st- & 2nd-Generation Arcade Hardware (`X1-001A`, `X1-010`, `TMP68301`, `X1-020`, `57.4449 Hz`)](./seta-1st-and-2nd-gen-arcade-hardware-x1-001a-x1-010-tmp68301-x1-020-574449hz-oct-dec-2026-mister-fpga-cores-and-roc-arcade-lessons-2026.md)
- [Toaplan V2 & Raizing/8ing `GP9001` Arcade Hardware Architecture](./toaplan-v2-and-raizing-8ing-gp9001-arcade-hardware-architecture-68000-dual-vdp-v25-hd647180-ymz280b-594hz-mister-fpga-k3-and-roc-arcade-lessons-2026.md)
- [Jotego `jtcores`, `jtframe`, SuperStation One & Analogue Pocket openFPGA Arcade (2026)](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)
- [MiSTer FPGA vs. Software Emulation: Arcade Latency & Cycle Accuracy (2026)](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
- [SuperStation One & MiSTer Pi (2026): Cyclone V FPGA Cost Curve & Dual-Output Arcade](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md)

### Primary External Sources

- [`kuzearcade/Arcade-NMK16_MiSTer` (GitHub — README, `v2026-12-03.1`, hardware tables & Cyclone V fit reports)](https://github.com/kuzearcade/Arcade-NMK16_MiSTer)
- [`kuzearcade/kuzecores` (GitHub — 4-bitstream / 97-set overview)](https://github.com/kuzearcade/kuzecores)
- [Coin-Op Collection Presents: NMK16 (_Super Spacefortress Macross_) — Patreon (May 23, 2026)](https://www.patreon.com/atrac17/posts/coin-op-presents-159070988)
- [MAME `src/mame/nmk/nmk16.cpp` (GitHub)](https://github.com/mamedev/mame/blob/master/src/mame/nmk/nmk16.cpp)
- [MAME 0.268 Release Notes (`nmk004.cpp` ROM extraction, `nmk16.cpp` PROM interrupts & timings, Jul 31, 2024)](https://www.mamedev.org/?p=540)
- [MAME 0.286 Changelog (`nmk_irq.cpp` standalone device refactor, Feb 25, 2026)](https://www.emu-france.com/news/122576-multi-mame-v0-286/)
- [r/MiSTerFPGA: NMK16 Core Released (`u/kuzearcade`, Sep 19, 2026)](https://www.reddit.com/r/MiSTerFPGA/comments/1wkwjcj/nmk16_core_released/)
