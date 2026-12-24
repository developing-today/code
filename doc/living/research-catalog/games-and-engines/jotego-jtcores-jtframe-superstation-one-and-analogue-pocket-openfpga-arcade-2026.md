# JOTEGO `jtcores`/`JTFRAME` (1,250+ Arcade Titles), RetroRemake SuperStation One & Analogue Pocket `openFPGA` (2026)

- **Slug**: `jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b052`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [MiSTer FPGA vs. Software Emulation: Arcade Latency & Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
  - [RetroArch Run-Ahead Preemptive Frames vs. FPGA Hardware Latency](./retroarch-runahead-preemptive-frames-vs-fpga-hardware-latency-2026.md)
  - [MAME 0.285–0.289 and FBNeo/Fightcade (2026)](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [exA-Arcadia and JVS/JAMMA Arcade Hardware Standards](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
  - [Starter: JOTEGO JTFRAME `jtsim` Scene Verification & MRA Catalog Patterns for ROC Arcade](./jotego-jtframe-jtsim-scene-verification-and-mra-catalog-patterns-for-roc-arcade.md)

## Executive Summary

By late 2026, hardware-accurate FPGA arcade preservation matured along both **open-source core engineering** and **affordable mainstream hardware**:

1. **JOTEGO `jtcores` / `JTFRAME`** ([github.com/jotego/jtcores](https://github.com/jotego/jtcores), GPL-3.0): Jose Tejada's multi-target arcade FPGA project crossed **1,250+ supported arcade titles** as of September 2026, pairing cycle-accurate Verilog/SystemVerilog cores with **open-source KiCAD arcade PCB schematics (`JTKICAD`)** and deterministic **`jtsim` scene-based verification** that compiles from a single `JTFRAME` abstraction to **MiSTer FPGA**, **Analogue Pocket (`openFPGA`)**, and additional FPGA boards.
2. **RetroRemake SuperStation One** ($249 USD, Batch 5 in-stock production in 2026; [RetroRemake](https://retroremake.co/pages/superstation%E1%B5%92%E2%81%BF%E1%B5%89), [Product Page](https://retroremake.co/products/superstation%E1%B5%92%E2%81%BF%E1%B5%89)): Brings an open-source, PSone-inspired **Cyclone V FPGA + 128 MB SDRAM** console with full **MiSTer FPGA core compatibility** (zero jailbreak), simultaneous digital HDMI (1536p/1440p) + analog CRT outputs (24-bit video DAC: VGA, DIN10, Composite, Component), dual PS1 SNAC ports, and optional optical/IO SuperDock.
3. **Analogue Pocket `openFPGA` Ecosystem**: Remains the premier portable FPGA arcade target, with active community arcade ports (e.g., JOTEGO cores, Irem M92, Pierco/ericlewis Q*Bert, Varvara FPGA) managed via open-source updaters (`pocket_updater`, `Pocket Sync`, `RetroDriven`) ([openFPGA Library](https://openfpga-library.github.io/analogue-pocket/), [Time Extension Guide](https://www.timeextension.com/guides/all-analogue-pocket-openfpga-cores-and-where-to-download-them)).

## Architecture & Evolution

### JOTEGO `JTFRAME` & `jtcores` Engineering Model (Verified)

- **Single-Source Multi-Target FPGA Framework**: Instead of writing separate top-level wrappers per FPGA board, `JTFRAME` abstracts SDRAM controllers, ROM loading, OSD menus, audio mixing, video timing, and standard arcade cabinet controls (`F2` service mode, `F3` reset, `T` tilt, `P` pause, coin/start/button mappings) across MiSTer FPGA, Analogue Pocket, and other targets ([jotego/jtcores](https://github.com/jotego/jtcores)).
- **Hardware Preservation Beyond RTL**: Many core folders include `sch/` directories containing **KiCAD schematics** reconstructed from original arcade PCBs using shared `JTKICAD` symbol libraries — turning the repository into both executable silicon logic and archival electrical documentation.
- **Automated Catalog & Scene Verification**:
  - `jtbin/game_list` is auto-generated directly from repository source metadata on every release (1,250+ titles as of Sept 2026), preventing documentation drift between supported ROM sets and catalog lists.
  - `jtsim -s <scene>` runs deterministic hardware simulations against captured game scenes (`cores/<name>/ver/<scene>`) to catch visual, timing, or audio regressions before synthesizing bitstreams.
- **IP & Distribution Hygiene**: Compiled bitstreams live in `JTBIN` (with early patron access via Patreon), strictly excluding copyrighted arcade ROMs.

### Hardware Platforms: SuperStation One vs. DE10-Nano vs. Analogue Pocket (Verified)

| Dimension               | RetroRemake SuperStation One (2026)                                                 | Terasic DE10-Nano (Classic MiSTer)   | Analogue Pocket (`openFPGA`)                                                   |
| ----------------------- | ----------------------------------------------------------------------------------- | ------------------------------------ | ------------------------------------------------------------------------------ |
| **FPGA & Memory**       | Altera/Intel Cyclone V + **128 MB SDRAM** built in                                  | Cyclone V SE + external SDRAM add-on | Dual FPGA (Cyclone V user FPGA + Cyclone 10)                                   |
| **Video Outputs**       | Simultaneous HDMI (`1536p`/`1440p`) + 24-bit DAC (VGA, DIN10, Composite, Component) | HDMI + optional analog IO board      | Built-in 1600x1440 LCD + optional HDMI Dock                                    |
| **Arcade / Legacy I/O** | Dual PS1 SNAC ports, 3x USB-A, Ethernet, Wi-Fi/BT, SuperDock expansion              | USB hub + SNAC via IO board          | Cartridge slot + Dock USB/2.4 GHz                                              |
| **Core Compatibility**  | Full MiSTer FPGA core compatibility out of the box (open source)                    | Canonical MiSTer target              | `openFPGA` ports (subset of MiSTer; built-in vs. openFPGA feature parity gaps) |
| **Price Anchor (2026)** | **$249 USD** (Standard, Batch 5)                                                    | ~$225+ board only (>$350+ kitted)    | ~$219+ handheld (+$99 Dock)                                                    |

## Design Trade-Offs & Failure Modes

- **Core-vs-Hardware Parity & Resource Ceilings**:
  1. _Analogue Pocket `openFPGA` Limits_: `openFPGA` cores do not always match built-in Analogue cores (e.g., sleep/save-state or display-filter differences depending on core implementation), and Cyclone V logic/BRAM budgets constrain late-90s 3D arcade systems (Model 2/3, Naomi remain out of reach for Cyclone V).
  2. _Patron-Gated Early Releases_: While JOTEGO's source is GPL-3.0, newest cores spend a window in patron-only beta before public `JTBIN` release — an important distinction for community preservation timelines.
  3. _ROM-Set Coupling & MRA Drift_: FPGA arcade cores depend on exact MAME ROM revisions mapped via `.mra` (MiSTer) or JSON data-slot descriptors (`openFPGA`); mismatched ROM dumps cause silent boot failures or corrupted graphics without clear checksum diagnostics unless updater tools validate hashes.

## Benchmarks, Standards & Cross-Platform / Wasm / Android Implications

- **Latency & Accuracy**: Hardware FPGA cores achieve sub-frame input-to-CRT latency (especially over SNAC + 24-bit analog DAC on SuperStation One) and cycle-accurate bus/sound-chip timing without OS scheduler jitter or audio buffer lag (see [MiSTer vs. Software Emulation](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)).
- **Cross-Platform / Wasm / Android**: FPGA bitstreams are hardware-specific and do not run in Wasm or Android, **but** their engineering artifacts — auto-generated game manifests (`jtbin/game_list`), `jtsim` scene-based regression harnesses, and strict ROM/metadata separation — transfer directly to software fantasy consoles and Wasm/Android arcade catalogs.

## Relevance to `developing-today/code` (ROC Arcade `#28437`, Homelab)

- **Source-Generated Catalog (`jtbin/game_list` Pattern)**: ROC Arcade Catalog (`#28437`) should generate its playable catalog index directly from cartridge manifest source metadata on every build, eliminating drift between `doc/roc-arcade-program/` docs and runnable cartridges.
- **Scene-Based Verification (`jtsim -s <scene>`)**: Pairing deterministic input scripts with named scene snapshots (`ver/<scene>`) gives ROC Arcade a lightweight, hardware-inspired regression harness for verifying boss phases, scrolling, and audio timing across host updates.
- **Standardized Arcade Cabinet Controls**: Adopting `JTFRAME`'s uniform operator keybindings (Service, Reset, Pause, Coin/Start, Tilt) across all ROC Arcade cartridges keeps UX consistent across desktop, handheld, and cabinet shells.

## Primary Citations

1. [GitHub — jotego/jtcores](https://github.com/jotego/jtcores) — GPL-3.0, 1,250+ supported titles (Sept 2026), `JTFRAME`, `JTBIN`, `jtsim -s <scene>`, `JTKICAD` schematics, standard arcade control bindings.
2. [RetroRemake — SuperStation One Overview](https://retroremake.co/pages/superstation%E1%B5%92%E2%81%BF%E1%B5%89) — Cyclone V FPGA, 128 MB SDRAM, 24-bit DAC simultaneous digital/analog outputs, dual PS1 SNAC, MiSTer FPGA compatibility.
3. [RetroRemake — SuperStation One (Batch 5) Product Page](https://retroremake.co/products/superstation%E1%B5%92%E2%81%BF%E1%B5%89) — $249 USD pricing and SuperDock bundle contents.
4. [Analogue Pocket `openFPGA` Library](https://openfpga-library.github.io/analogue-pocket/) — Active 2026 community arcade cores (e.g., Q*Bert Apr 2026).
5. [Time Extension — All Analogue Pocket OpenFPGA Cores & Updaters](https://www.timeextension.com/guides/all-analogue-pocket-openfpga-cores-and-where-to-download-them) — `pocket_updater`, `Pocket Sync`, `RetroDriven`, Irem M92, Varvara FPGA, built-in vs. `openFPGA` parity caveats.
