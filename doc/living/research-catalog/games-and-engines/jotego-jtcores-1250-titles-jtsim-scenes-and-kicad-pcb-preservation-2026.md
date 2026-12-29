# JOTEGO jtcores (1,250+ Titles, Sep 2026): Multi-Target FPGA Preservation, jtsim Scene Verification & KiCAD PCB Schematics

- **Slug**: `jotego-jtcores-1250-titles-jtsim-scenes-and-kicad-pcb-preservation-2026`
- **Category**: FPGA Arcade Preservation, Hardware Verification & Catalog Governance
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [JOTEGO jtsim Scene Regression & ROM-Free Distribution for ROC Arcade Starter](./jotego-jtsim-scene-regression-and-rom-free-distribution-for-roc-arcade-starter.md)
  - [JOTEGO jtcores, JTFRAME, SuperStation One & Analogue Pocket openFPGA Arcade (2026)](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)
  - [JOTEGO JTFRAME, jtsim Scene Verification & MRA Catalog Patterns for ROC Arcade](./jotego-jtframe-jtsim-scene-verification-and-mra-catalog-patterns-for-roc-arcade.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

As of **September 2026**, Jose Tejada's (**JOTEGO**) **`jtcores`** repository surpassed **1,250+ supported arcade titles** across MiSTer FPGA, Analogue Pocket, MiST, SiDi, NeptUNO, and MultiCore 2+, with the supported game catalog (`jtbin/game_list`) auto-generated directly from source on every release ([jotego/jtcores](https://github.com/jotego/jtcores), [jotego/jtpremium](https://github.com/jotego/jtpremium)). Beyond cycle-accurate Verilog cores, JOTEGO's engineering discipline—**deterministic `jtsim -s <scene>` hardware regression harnesses**, **shared open-source KiCAD PCB schematics (`JTKICAD`)**, **reusable FM sound-chip RTL (`YM2612`, `YM2203`, `YM2151`)**, and strict **ROM-free binary distribution**—provides a battle-tested blueprint for managing a large, multi-target arcade catalog like **ROC Arcade (`#28437`)**.

## 2. Architecture & Preservation Pillars

| Pillar                                 | JOTEGO Implementation                                                                                                                                                                                                                                                            | Why It Scales Past 1,250 Titles                                                                                       |
| -------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| **Single-Source Catalog Generation**   | `jtbin/game_list` is generated automatically from `jtcores` source metadata on each release; MiSTer Downloader consumes `jtbindb.json.zip` via `/media/fat/downloader.ini` ([jtcores](https://github.com/jotego/jtcores), [jtpremium](https://github.com/jotego/jtpremium))      | Eliminates manual wiki/README drift between implemented titles and published binaries                                 |
| **Scene-Based Verification (`jtsim`)** | Per-core verification suites (e.g., `cores/rastan/ver/rbisland`) invoke `jtsim -s <scene>` against external `$JOTEGO/scenes/...` capture fixtures ([jtcores](https://github.com/jotego/jtcores))                                                                                 | Isolates proprietary game state fixtures outside the public repo while keeping visual/timing regressions reproducible |
| **Shared Silicon & PCB Schematics**    | Reusable FM audio cores (**YM2612**, **YM2203**, **YM2151**) shared across MegaDrive, NeoGeo & arcade cores; per-core `sch/` KiCAD schematics using common `JTKICAD` symbols ([JOTEGO Patreon](https://www.patreon.com/cw/jotego), [jtcores](https://github.com/jotego/jtcores)) | Amortizes chip-level engineering across dozens of boards and preserves physical PCB repair knowledge                  |
| **Strict Clean-Room Distribution**     | `JTFRAME` compiles one RTL tree to MiSTer, Analogue Pocket, MiST, SiDi, NeptUNO & MultiCore 2+; distributing compiled core binaries with copyrighted ROMs is explicitly prohibited ([jtcores](https://github.com/jotego/jtcores))                                                | Keeps open-source preservation legally clean while enabling automated user-side ROM patching/loading                  |

## 3. Trade-Offs & Failure Modes

- **External Fixture Coupling (`$JOTEGO/scenes`)**: Keeping scene test fixtures outside the public repository is legally necessary for commercial arcade ROM dumps, but means external contributors cannot run `jtsim -s <scene>` without local dumps or patron fixtures—ROC Arcade's own original games avoid this by checking deterministic input-replay fixtures directly into the repo.
- **Multi-Target `JTFRAME` Build Matrix**: Supporting more FPGA boards in `JTFRAME` than are pre-built in `JTBIN` shifts synthesis burden onto end users for minority targets, mirroring the native/Wasm/Android CI matrix trade-off in `developing-today/code`.

## 4. Concrete Relevance to `developing-today/code` (ROC Arcade Catalog `#28437`)

- **Auto-Generated Catalog Manifest (`CENSUS.json` / `game_list`)**: Follow `jtcores`'s rule that the human-readable game list and downloader index (`jtbindb.json.zip`) are strictly derived build outputs from game manifests—never hand-edited lists.
- **Per-Game Golden Scene Verification (`ver/<scene>`)**: Pair every ROC Arcade cartridge with deterministic input-replay scenes (analogous to `jtsim -s <scene>`) so visual, audio, and physics regressions are caught automatically in CI before publishing to `launchpad`.

## 5. Verification & Epistemic Notes

- **Verified Facts**: 1,250+ supported titles (September 2026), source-generated `jtbin/game_list`, `jtsim -s <scene>` workflow (`cores/rastan/ver/rbisland` + `$JOTEGO/scenes/...`), `sch/` KiCAD schematics with `JTKICAD` symbols, reusable `YM2612`/`YM2203`/`YM2151` audio implementations, `JTFRAME` multi-platform targets (MiSTer, Analogue Pocket, MiST, SiDi, NeptUNO, MultiCore 2+), `jtbindb.json.zip` MiSTer Downloader entry, and prohibition on bundling core binaries with copyrighted ROMs are verified directly from `github.com/jotego/jtcores`, `github.com/jotego/jtpremium`, and `patreon.com/cw/jotego`.
