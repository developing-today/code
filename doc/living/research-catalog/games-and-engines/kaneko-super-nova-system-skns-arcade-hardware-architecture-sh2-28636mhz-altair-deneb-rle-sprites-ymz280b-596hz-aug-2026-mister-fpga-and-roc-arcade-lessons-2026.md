# Kaneko Super Nova System (`SKNS`) Arcade Hardware Architecture (`SH-2` 28.636 MHz, `ALTAIR`/`DENEB` RLE Sprites, `YMZ280B`, 59.597 Hz, Aug 2026 MiSTer FPGA Core) and ROC Arcade Lessons

- **Category**: Games & Engines (`games-and-engines`, Research Library Lane 1)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane1-b212-v1`
- **Refs**: `#28437`, `#20785`

---

## Executive Summary

The **Super Kaneko Nova System (`SKNS`)** (1996–2002) was Kaneko's final proprietary arcade platform—a modular JAMMA motherboard-and-cartridge architecture pairing a **Hitachi SH-2** (`SH7604`) CPU at **`28.636 MHz`**, dual custom 208-pin QFP video ASICs (**`ALTAIR`** and **`DENEB`**) supporting **RLE-encoded sprites** and `16x16x8` tilemaps over a `320x240` `32,768`-color (`59.597100 Hz`) raster display, and a single **Yamaha `YMZ280B`** ADPCM/PCM sound chip at **`16.666666 MHz`** ([`mame/src/mame/kaneko/suprnova.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/kaneko/suprnova.cpp), [Games Database `senknow` MAME XML](https://www.gamesdatabase.org/mame-rom/senknow), [Super Kaneko Nova System — Wikipédia](https://fr.wikipedia.org/wiki/Super_Kaneko_Nova_System)). Despite a compact library, SKNS produced cult-classic vertical shoot-'em-ups (**_Cyvern: The Dragon Weapons_**, **_Sengeki Striker_**), Mitchell's sphere-matching pioneer **_Puzz Loop_** (direct ancestor of _Zuma_), and the **_Gals Panic 4 / S / S2 / S3 / SE_** series ([Audiovisual Identity Database](https://www.avid.wiki/Kaneko_Super_Nova_System)).

In **August–September 2026**, SKNS achieved a major FPGA preservation milestone when Sega Saturn & PsikyoSH core author **Sergiy "srg320" Dvodnenko** (with Brendan Saricks / `TheJesusFish`) released **`srg320/Arcade-SKNS_MiSTer`** (initial public release August 18, 2026; updated `Arcade-SKNS_20260918.rbf`, commit `001965f`, September 18, 2026), running on a **single 64 MB SDRAM module** and contributing its `screen_rotate_two.sv` vertical-rotation module back to `MiSTer-devel/Arcade-Psikyo_MiSTer` ([`srg320/Arcade-SKNS_MiSTer`](https://github.com/srg320/Arcade-SKNS_MiSTer), [`Arcade-Psikyo_MiSTer/README.md`](https://github.com/MiSTer-devel/Arcade-Psikyo_MiSTer/blob/master/README.md)).

---

## 1. Hardware Architecture & Subsystem Breakdown

Kaneko designed SKNS in 1996 to compete with mid-1990s 32-bit 2D cartridge systems (Psikyo SH-2, IGS PGM, Capcom CPS-2/3) while keeping motherboard complexity low: one RISC CPU, two custom video ASICs, one integrated sample-playback audio chip (no dedicated Z80 sound CPU), and color-coded regional cartridges.

| Subsystem                       | Verified Specification                                                                                                                                                                                 | Source / Notes                                                                                                                                                                                                                         |
| :------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Main CPU**                    | **Hitachi SH-2** (`SH7604`) @ `28.636 MHz` (`28.638 MHz` in MAME XML); program ROM mapped at `0x04000000`                                                                                              | [`mame/src/mame/kaneko/suprnova.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/kaneko/suprnova.cpp), [Arcade Database `galpans2j`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=galpans2j&search_id=&lang=en) |
| **Board Oscillators (`XTALs`)** | `28.636 MHz` (SH-2), `33.3333 MHz` (divided by 2 → `16.666666 MHz` audio), `21.504 MHz` (video timing)                                                                                                 | [`suprnova.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/kaneko/suprnova.cpp)                                                                                                                                             |
| **Custom Video ASICs**          | **`ALTAIR`** (`BY006-224`, QFP208) and **`DENEB`** (`BY007-32F`, QFP208) + `D49307` glue                                                                                                               | [`suprnova.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/kaneko/suprnova.cpp)                                                                                                                                             |
| **Graphics Pipeline**           | `320x240` raster (`59.597100 Hz` refresh), `32,768` colors (15-bit RGB), `16x16x8` raw tilemaps (`tiles0`), **RLE-encoded sprites** with zoom & blending                                               | [Games Database `senknow`](https://www.gamesdatabase.org/mame-rom/senknow), [`suprnova.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/kaneko/suprnova.cpp)                                                                 |
| **Audio Subsystem**             | **Yamaha `YMZ280B`** @ `16.666666 MHz` (stereo 8-channel ADPCM/PCM; _not_ YMF271 OPX)                                                                                                                  | [Games Database `senknow`](https://www.gamesdatabase.org/mame-rom/senknow), [Wikipédia](https://fr.wikipedia.org/wiki/Super_Kaneko_Nova_System)                                                                                        |
| **Cartridge & BIOS**            | Interchangeable JAMMA cartridge + region-coded motherboard BIOS (`VER. 1.0.0K`, `VER. 1.0.0E`); cartridge shell colors: White (Japan), Light Blue (Europe), Dark Blue (USA), Green (Asia), Red (Korea) | [Wikipédia](https://fr.wikipedia.org/wiki/Super_Kaneko_Nova_System), [AVID Wiki](https://www.avid.wiki/Kaneko_Super_Nova_System)                                                                                                       |
| **Orientation & I/O**           | Horizontal (`ROT0`) or vertical `TATE` (`ROT270` / rotated) JAMMA; 2-player 8-way joystick, 3 buttons, 2 coin chutes, service/tilt                                                                     | [Games Database `senknow`](https://www.gamesdatabase.org/mame-rom/senknow)                                                                                                                                                             |

_Verification note_: Older secondary summaries occasionally conflate Kaneko's `SKNS` audio hardware with Jaleco/Seibu's `YMF271` (OPX); MAME's `suprnova.cpp` XML and board documentation confirm SKNS uses **`YMZ280B`** at `16.666666 MHz` (derived from the `33.3333 MHz` crystal).

---

## 2. Design Trade-Offs & Failure Modes

### 2.1 Single-CPU `SH-2` + `YMZ280B` Simplicity vs. Bus Contention

By pairing a `28.636 MHz` SH-2 directly with a `YMZ280B` (which streams 8 channels of 4-bit ADPCM or 8/16-bit PCM directly from its own sample ROM without needing a Z80 coprocessor), Kaneko eliminated inter-CPU latch synchronization bugs and dual-board BOM overhead. The trade-off is that **all game logic, sprite-list construction, and audio register writes share the SH-2's bus**: in `tmcleroy/spelunkomp`'s SH-2 bus-timing analysis of Psikyo and Kaneko Super Nova boards, wait-state settings programmed into the SH-2 bus controller directly shape frame-time budgets and slowdown behavior ([`tmcleroy/spelunkomp`](https://github.com/tmcleroy/spelunkomp)).

### 2.2 RLE-Encoded Sprites & Blending Quirks (`ALTAIR` / `DENEB`)

Hardware RLE sprite compression let Kaneko pack lush high-color artwork (_Gals Panic S/S2/S3_, _Cyvern_ bosses) into economical mask ROMs, but RLE decoding and `ALTAIR`/`DENEB` alpha/priority blending remain the hardest subsystems to reproduce accurately:

- **MAME status (`0.289`)**: `kaneko/suprnova.cpp` remains marked **`status: imperfect`** with **`savestate: unsupported`** ([`mdk.cab` MAME `0.289` `puzzloopu`](https://mdk.cab/game/puzzloopu)), reflecting long-standing blending/raster subtleties documented across MAME's `suprnova.cpp` history.
- **MiSTer FPGA WIP status (`001965f`, Sep 2026)**: `srg320/Arcade-SKNS_MiSTer` explicitly lists two open sprite/demo bugs:
  1. **_Gals Panic 4_**: inaccurate sprite rendering and demo freeze.
  2. **_Saru-Kani-Hamu-Zou_ / _VS Block Breaker_**: inaccurate sprite rendering ([`srg320/Arcade-SKNS_MiSTer`](https://github.com/srg320/Arcade-SKNS_MiSTer)).
- **Verification Provenance (`fpga-verified-against`, Nov 2026)**: Independent FPGA provenance tracking flags `Arcade-SKNS` (`001965f1`) as **MAME-derived** rather than logic-analyzer-verified against original `ALTAIR`/`DENEB` silicon ([`alamone/fpga-verified-against`](https://alamone.github.io/fpga-verified-against/results/)). Until `ALTAIR`/`DENEB` decapping or PCB bus captures occur, edge-case blending and sprite-overflow behaviors remain an open preservation gap.

### 2.3 Regional Lockout & Preservation Friction

SKNS enforces BIOS-to-cartridge region checks across five color-coded territories, which historically complicated multi-region cabinet operation and motivated community modded multi-region BIOS patches ([NEO-ARCADIA Forum](https://www.neo-arcadia.com/forum/viewforum.php?style=9&f=14), [RetroBIOS Arcade Index](https://abdess.github.io/retrobios/systems/arcade/)).

---

## 3. 2026 Preservation Ecosystem & Comparative Positioning

| Platform                                | Main CPU              | Video Pipeline                                                       | Audio                        | Refresh     | 2026 MiSTer FPGA Status                                                               |
| :-------------------------------------- | :-------------------- | :------------------------------------------------------------------- | :--------------------------- | :---------- | :------------------------------------------------------------------------------------ |
| **Kaneko Super Nova (`SKNS`, 1996)**    | `SH-2` (`28.636 MHz`) | `ALTAIR` + `DENEB` (RLE sprites, `16x16x8` tiles, `320x240`, 15-bit) | `YMZ280B` (`16.667 MHz`)     | `59.597 Hz` | **`srg320/Arcade-SKNS_MiSTer`** (Aug–Sep 2026, WIP, single 64 MB SDRAM; MAME-derived) |
| **Psikyo SH-2 (`PS3V1`/`PS5V2`, 1997)** | `SH-2` (`28.636 MHz`) | Custom sprite-list VDP + tilemaps (`320x224`)                        | `YMF278B` (OPL4)             | `~60 Hz`    | `MiSTer-devel/Arcade-Psikyo_MiSTer` (adopted SKNS `screen_rotate_two.sv`)             |
| **Capcom CPS-3 (1996)**                 | `SH-2` (`25 MHz`)     | Custom `PPU` + SIMM decryption (`384x224`)                           | Custom 16-ch PCM             | `59.599 Hz` | `jotego/jtcps3` (2026 active dev)                                                     |
| **Cave CV1000 (2004)**                  | `SH-3` (`133 MHz`)    | `EP1C12` FPGA blitter (`320x240`)                                    | `YMZ770C`                    | `60.018 Hz` | Emulated (MAME/blitter slowdown modeling)                                             |
| **Toaplan V2 / Raizing (1991–1999)**    | `68000` (`16 MHz`)    | Dual `GP9001` VDPs (`320x240`)                                       | `YMZ280B` / `YM2151` + `V25` | `59.4 Hz`   | MiSTer FPGA (`k3` / JT cores)                                                         |

Beyond MiSTer FPGA, SKNS is supported across **MAME `0.289`**, **FinalBurn Neo / Fightcade** (_Cyvern_, _Sengeki Striker_, _Puzz Loop_, _Gals Panic S/S2/S3/4/SE_, _Guts'N_, _Jan Jan Paradise_ — [`fightcade-fbneo/whatsnew.html`](https://github.com/fightcadeorg/fightcade-fbneo/blob/master/whatsnew.html)), and late-2026 handheld frontends such as Vita's ReBOX ([ReBOX Changelog, Dec 2026](https://store.brewology.com/vita/rebox/changelog/)).

---

## 4. Cross-Platform, Wasm & Android Implications

- **Save-State & Rollback Constraint**: Because MAME's `suprnova.cpp` marks `savestate: unsupported`, rollback netplay engines (Fightcade/FBNeo vs. MAME) must explicitly serialize the full SH-2 cache/FRT state, `YMZ280B` ADPCM step predictors, and `ALTAIR`/`DENEB` sprite/tilemap registers. For Wasm/Android retro hosts, deterministic snapshot serialization of compressed RLE sprite caches is mandatory before enabling rewind or GGPO rollback.
- **TATE (`ROT270`) Rotation Pipeline**: SKNS's standout vertical shmups (_Cyvern_, _Sengeki Striker_) run at `240x320` rotated `TATE`. `srg320`'s reusable `screen_rotate_two.sv` module demonstrates how cleanly decoupling a dedicated rotation/scanout stage lets multiple arcade cores share zero-tear portrait/landscape framing—directly analogous to a shared post-process rotation pass in a Wasm/WebGPU or Android Vulkan host.
- **Fractional Refresh (`59.597100 Hz`)**: Like CPS-3 (`59.599 Hz`), SKNS runs ~0.67% slower than nominal `60.00 Hz`. Fixed-60 Hz Android/WebGL2 displays need VRR or dynamic audio rate resampling on the `YMZ280B` stream to avoid periodic frame judder or audio underruns.

---

## 5. Concrete Relevance & Actionable Lessons for ROC Arcade (`#28437`)

1. **RLE Sprite Packing vs. Deterministic Decode Budgets**: SKNS shows that hardware RLE compression dramatically shrinks cartridge ROM size, but irregular RLE decode costs create opaque edge cases when emulated. In **ROC Arcade** cartridges, prefer fixed-stride indexed atlases or pre-decoded GPU texture pages at cartridge load time rather than per-scanline RLE decompression inside the hot frame loop.
2. **Shared Rotation & Aspect-Ratio Stage (`screen_rotate_two` Pattern)**: Just as `Arcade-Psikyo_MiSTer` reused `Arcade-SKNS_MiSTer`'s `screen_rotate_two.sv`, ROC Arcade's host renderer should expose a single declarative `orientation: Horizontal | TateCw | TateCcw` surface contract so vertical shmups (_Cyvern_/_Sengeki Striker_ style) and horizontal puzzle games (_Puzz Loop_ style) share identical input-remapping and bezel/integer-scaling code.
3. **Single-Chip Sample Audio Simplicity (`YMZ280B` Lesson)**: Dropping a separate sound CPU in favor of a memory-mapped 8-channel PCM/ADPCM mixer kept SKNS's audio deterministic and low-latency. ROC Arcade's audio host ABI should similarly expose a fixed-channel sample/ADPCM command ring written directly by the main game step rather than requiring an asynchronous audio-script coprocessor.
4. **Provenance Labeling for Emulated vs. Hardware-Verified Specs**: Mirror `alamone/fpga-verified-against`'s distinction between software-derived and hardware-measured timing when documenting ROC Arcade reference targets and cabinet timing profiles.

---

## 6. Newly Queued Related Items (Lane 1 Follow-Ups)

- **Seta 1st-Gen (`X1-001A` / `X1-010`) & Seta 2 (`ST-0016` / `SSV`) Arcade Hardware**: 16-bit/32-bit sprite-blitter architectures (_Twin Eagle_, _Caliber .50_, _Meta Fox_, _Gundhara_) and MiSTer FPGA preservation status.
- **Taito `TNZS` (_The NewZealand Story_) & Kaneko `Pandora` (`Kaneko 16`) Hardware**: Nov 2026 MiSTer FPGA Kaneko Pandora core (`Pixel Cherry Ninja Ep. 400`) and Kaneko's pre-SKNS 68000 + `VIEW2` lineage (_Cyvern_ predecessor _Air Buster_ / _Blazeon_ / _Gals Panic_).
- **`tmcleroy/spelunkomp` Native Arcade Decompilation & SH-2 Bus Timing**: Recompiling Cave/Psikyo/SKNS arcade games to native hosts while modeling original CPU/bus slowdown accurately.

---

## 7. Primary Citations & Sibling Cross-Links

### Primary External Sources

- [`srg320/Arcade-SKNS_MiSTer` (GitHub — Aug/Sep 2026 MiSTer FPGA Core, `001965f`)](https://github.com/srg320/Arcade-SKNS_MiSTer)
- [`mame/src/mame/kaneko/suprnova.cpp` (MAME Official SKNS Driver — XTALs, `ALTAIR`/`DENEB`, RLE sprites)](https://github.com/mamedev/mame/blob/master/src/mame/kaneko/suprnova.cpp)
- [`MiSTer-devel/Arcade-Psikyo_MiSTer/README.md` (`screen_rotate_two.sv` reuse from `Arcade-SKNS_MiSTer`)](https://github.com/MiSTer-devel/Arcade-Psikyo_MiSTer/blob/master/README.md)
- [`alamone/fpga-verified-against` Results (Nov 2026 — `Arcade-SKNS` `001965f1` provenance)](https://alamone.github.io/fpga-verified-against/results/)
- [Games Database: `senknow` MAME XML (`SH-2`, `YMZ280B` `16.666666 MHz`, `320x240` @ `59.597100 Hz`)](https://www.gamesdatabase.org/mame-rom/senknow)
- [`mdk.cab`: `puzzloopu` MAME `0.289` Metadata (`status: imperfect`, `savestate: unsupported`)](https://mdk.cab/game/puzzloopu)
- [`tmcleroy/spelunkomp` (SH-2 Bus-Timing Analysis across Psikyo & Kaneko Super Nova)](https://github.com/tmcleroy/spelunkomp)
- [Super Kaneko Nova System — Wikipédia (Cartridge Region Color Coding & Hardware Overview)](https://fr.wikipedia.org/wiki/Super_Kaneko_Nova_System)
- [Audiovisual Identity Database: Kaneko Super Nova System (1996–2002 BIOS Revisions & Library)](https://www.avid.wiki/Kaneko_Super_Nova_System)
- [`fightcade-fbneo/whatsnew.html` (FBNeo SKNS Driver & Title Coverage)](https://github.com/fightcadeorg/fightcade-fbneo/blob/master/whatsnew.html)

### Sibling Cross-Links (`doc/living/research-catalog/games-and-engines/`)

- [Psikyo `68EC020` & `SH-2` Arcade Hardware Architecture (`YM2610`/`YMF278B`, 2026 MiSTer FPGA)](./psikyo-68ec020-and-sh2-arcade-hardware-architecture-ym2610-ymf278b-opl4-ps3v1-ps5v2-2026-mister-fpga-sprite-list-buffering-and-roc-arcade-lessons-2026.md)
- [Capcom CPS-3 Arcade Hardware Architecture (`SH-2`, SIMM Decryption, `59.599 Hz`, `jtcps3`)](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
- [Cave CV1000 `SH-3` Danmaku Arcade Hardware (`EP1C12` FPGA Blitter, `60.018 Hz`)](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)
- [Toaplan V2 & Raizing/8ing `GP9001` Arcade Hardware (`68000`, `YMZ280B`, `59.4 Hz`)](./toaplan-v2-and-raizing-8ing-gp9001-arcade-hardware-architecture-68000-dual-vdp-v25-hd647180-ymz280b-594hz-mister-fpga-k3-and-roc-arcade-lessons-2026.md)
- [IGS PGM PolyGame Master Arcade Hardware (`68000`, `IGS023`, `ICS2115`)](./igs-pgm-polygame-master-arcade-hardware-architecture-68000-20mhz-igs023-zoom-ics2115-wavetable-igs027a-arm7-cave-single-pcb-mister-fpga-and-roc-arcade-lessons-2026.md)
- [Taito L System Arcade Hardware (`TC0090LVC`, 1/2/3-Z80 Scaling, Nov 2026 MiSTer FPGA)](./taito-l-system-arcade-hardware-architecture-tc0090lvc-1-2-3-z80-ym2203-ym2610-mc68705-nov-2026-mister-fpga-and-roc-arcade-lessons-2026.md)
