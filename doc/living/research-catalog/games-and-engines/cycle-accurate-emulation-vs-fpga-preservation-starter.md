# Cycle-Accurate Software Emulation (`ares`) vs. FPGA Hardware Preservation (MiSTer / Analogue)

- **Status**: `r2` (Deep Research Article — Promoted from `r1` Starter Draft)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Ares Emulator (v142–v148): Multi-System Preservation & `libco`](./ares-multi-system-preservation-emulator-2026.md)
  - [MAME 0.285–0.289 & FBNeo/Fightcade (2026): C++20, Lua Plugins, CHD Preservation, and GGPO Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)

## Executive Summary

Digital game preservation splits into two primary engineering paradigms: **cycle-accurate software emulation**—exemplified by `ares` (ISC-licensed C++ descendant of `higan`/`bsnes`, reaching `v148` on May 30, 2026)—and **reconfigurable hardware synthesis (FPGA)**—exemplified by the **MiSTer FPGA** ecosystem (Terasic `DE10-Nano` Cyclone V SoC + SDRAM add-on) and **Jotego's `jtcores`** (1,250+ supported arcade titles as of September 2026). Contrary to popular marketing, FPGA synthesis is not inherently "more accurate" than software emulation: accuracy is governed by reverse-engineering fidelity (decapped silicon, logic-analyzer traces, and bus-contention models), not the execution medium. Instead, the decisive architectural divide lies in **concurrency, buffering, and display I/O**: FPGAs execute sub-components in true physical parallel with zero-frame analog CRT output (or ~4 scanlines on HDMI with `vsync_adjust=2`), whereas `ares` serializes cooperative `libco` threads onto a general-purpose CPU and relies on OS swapchains, VRR/FreeSync, or speculative **run-ahead** to close the glass-to-glass latency gap.

## Architecture & Timing Models

### Cycle-Accurate Software Emulation (`ares` / `libco`)

- **Cooperative Coroutine Synchronization (`libco`)**: Rather than advancing a system in coarse scanline or frame batches, `ares` gives each hardware chip (CPU, PPU, APU, DSP, DMA, coprocessors) its own `libco` stack and cooperative thread. Each component runs ahead until it reaches a shared bus read/write or synchronization boundary, then yields (`co_switch`) to the lagging component ([ares Releases](https://github.com/ares-emulator/ares/releases)).
- **Modern `v148` Stack (May 30, 2026)**: `ares v148` (300 commits) pairs this timing core with N64 CPU/RSP JIT rewrites, a `libco`-threaded PlayStation 1 core, macOS Metal as the default backend (removing legacy OpenGL on macOS), Windows OpenGL 4.6, `SDL 3.4.4`, `librashader 0.10.1` + `slang-shaders` for authentic CRT phosphor/aperture-grille simulation, `MoltenVK 1.4.1`, `libchdr 0.3.0`, `--kiosk` mode, per-core input mappings, and manual integer scaling ([ares Releases](https://github.com/ares-emulator/ares/releases)).
- **Deterministic Inspection**: Because all state lives in host RAM under a readable C++ AST, developers can attach debuggers, dump cycle-exact trace logs, run automated regression suites in CI, and preserve the source code independently of any silicon vendor's proprietary synthesis toolchain.

### FPGA Hardware Preservation (MiSTer / `jtcores` / Analogue)

- **Physical Parallelism in RTL**: FPGA cores describe target hardware in Verilog or VHDL, synthesizing actual flip-flops, LUTs, and block RAM on a Terasic `DE10-Nano` (Intel Cyclone V FPGA + dual-core ARM Cortex-A9 HPS) paired with an external low-latency SDRAM board for cores like NES, SNES, PlayStation, and arcade boards ([MiSTer Requirements](https://mister-devel.github.io/MkDocs_MiSTer/setup/requirements/)).
- **Arcade Core Scale (`jotego/jtcores`)**: Jotego's `JTFRAME` and `jtcores` project translates arcade PCBs—often verified against KiCAD schematics and scene-level Verilog simulations (`jtsim`)—into portable FPGA cores targeting both MiSTer and Analogue Pocket, covering 1,250+ arcade titles as of September 2026 ([jotego/jtcores](https://github.com/jotego/jtcores)).
- **Real-Time Scanout**: Because the FPGA clocks video generation directly without an OS compositor or frame backbuffer, analog RGB/YPbPr output via the MiSTer IO board delivers **zero added frame buffering** relative to original hardware. Over HDMI, MiSTer's scaler offers `vsync_adjust=2` (low-latency sync mode), reducing scaler buffering to roughly **4 scanlines** (~0.25 ms at 60 Hz), compared to up to ~2 frames in buffered compatibility modes (`vsync_adjust=0` or `1`) ([MiSTer Lag Explained](https://mister-devel.github.io/MkDocs_MiSTer/advanced/lag/)).

## Input Latency, Display Sync & Head-to-Head Comparison

| Dimension                         | `ares` (Cycle-Accurate Software)                                              | MiSTer FPGA (`DE10-Nano` + `jtcores`)                                                            | Notes / Trade-off                                                                |
| :-------------------------------- | :---------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------- |
| **Concurrency Model**             | Serialized `libco` coroutines on host CPU                                     | True parallel RTL gates/flip-flops                                                               | Software hits single-thread CPU ceilings on 5th-gen+ systems                     |
| **Analog 15 kHz CRT Output**      | Requires custom GPU timings (`CRT Emudriver`)                                 | Native zero-buffer analog RGB/VGA via IO board                                                   | MiSTer matches original console scanout timing directly                          |
| **HDMI / Modern Display Latency** | OS swapchain + compositor (~1–3 frames); mitigated by 120 Hz+ VRR & run-ahead | `vsync_adjust=2` (~4 scanlines) on compatible 60/120 Hz VRR displays                             | High-polling USB (`1000 Hz` = 0.5 ms avg vs `125 Hz` = 4 ms avg) matters on both |
| **Save States & Rewind**          | Mature across most cores                                                      | Rare / core-dependent (hard to snapshot live RTL RAM/registers)                                  | Software dominates for debugging, speedrun practice, and accessibility           |
| **Shaders & Scaling**             | `librashader 0.10.1` + `slang-shaders` + integer scaling                      | Hardware scanline/shadow-mask filters on HDMI scaler                                             | Software shaders offer richer CRT phosphor/halation fidelity on 4K OLEDs         |
| **Netplay & Rollback**            | None built into `ares` (FBNeo/Fightcade leads via GGPO)                       | Limited / experimental (`SNAC` is local-only)                                                    | Software is required for deterministic rollback netplay                          |
| **Preservation Longevity**        | Pure ISO C++ compiles on future CPUs indefinitely                             | RTL is portable, but synthesis relies on vendor EDA (Quartus/Vivado) & aging `DE10-Nano` silicon | Open-source C++ + open Verilog RTL together form the strongest archive           |

### Run-Ahead & 120 Hz VRR: Closing the Software Latency Gap

- **USB Polling Quantization**: On MiSTer (and PCs), USB polling runs asynchronously to vertical sync. At default `125 Hz` (`8 ms` interval), an input has a 50% chance of missing a 60 Hz (`16.67 ms`) frame boundary; bumping USB polling to `1000 Hz` (`1 ms` interval, `0.5 ms` average lag) drops missed-frame odds to ~1/16 ([MiSTer Lag Explained](https://mister-devel.github.io/MkDocs_MiSTer/advanced/lag/)).
- **Run-Ahead Speculation**: Libretro's **Run-Ahead** technique executes 1–2 frames ahead silently using fast save-state serialization and discards intermediate frames when new input arrives, stripping out both emulator swapchain lag and even the original game's internal 1–2 frame polling delay ([Libretro Run-Ahead Docs](https://docs.libretro.com/guides/runahead/)). However, run-ahead multiplies CPU cost, breaks if a core's save states are incomplete or slow, and is absent from `ares` itself (which prioritizes strict single-timeline fidelity).
- **120 Hz+ VRR / FreeSync**: Pairing a software emulator with a 120 Hz–240 Hz VRR display and exclusive/direct flip presentation lets frames scan out in `4.1–8.3 ms` rather than `16.67 ms`, bringing well-tuned PC emulation within ~1 frame of MiSTer HDMI—though still behind MiSTer's zero-buffer analog CRT path.

## Failure Modes & Cross-Platform / Wasm / Android Implications

- **`libco` Portability Ceiling**: `ares`'s `libco` relies on native CPU-architecture assembly context-switching (`x86_64`, `aarch64`, etc.). It cannot target `wasm32-unknown-unknown` cleanly without heavy Asyncify/stack-switching overhead, and its single-threaded cycle-stepping demands high IPC desktop CPUs—making it unsuitable for low-power Android handsets or browser Wasm sandboxes.
- **FPGA Hardware & Toolchain Lock-In**: The `DE10-Nano` Cyclone V is a decade-old 28 nm FPGA with finite logic elements (110K LEs), capping complex 3D systems (N64/Saturn push its limits) and requiring Intel Quartus for bitstream compilation. While `DE10-Nano` clones have lowered hardware cost, long-term preservation still depends on keeping Verilog/VHDL RTL open and simulatable via open tools (`Verilator`/`Icarus`) alongside C++ reference models.
- **False Equivalence of "FPGA = Cycle-Accurate"**: An FPGA core written from behavioral guesses will still exhibit timing bugs, palette mismatches, or audio drift—just as a high-level software emulator does. Only decapped-chip documentation, schematic capture (like Jotego's KiCAD repos), and hardware test ROMs guarantee fidelity.

## Relevance to `ROC Arcade`, `id`, `Launchpad`, `Super`, and `Fleet`

- **`ROC Arcade` (`#28437`)**:
  - **Input-to-Glass Budget**: Adopt MiSTer's `1000 Hz` polling discipline and VRR-aware frame pacing in native `ROC Arcade` hosts; avoid double-buffered swapchains when single-flip/mailbox presentation is available.
  - **Deterministic Simulation Over Wall-Clock**: Mirror `ares`'s deterministic state-stepping model (fixed timestep, zero unseeded entropy) so `ROC Arcade` games support instant save states, replays, and rollback netplay (see [MAME & FBNeo/Fightcade GGPO Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)).
  - **CRT Aesthetics Without Hardware Lock-In**: Integrate `slang`-compatible CRT shaders (à la `librashader`) and strict integer scaling modes so browser/desktop/Android players get crisp retro presentation without requiring an FPGA stack.
- **`id`, `Launchpad`, `Super`, & `Fleet`**: Preservation artifacts (ROM/CHD manifests, shader packs, deterministic replay logs) fit `id`'s content-addressed BLAKE3 storage model cleanly, while `Launchpad`/`Fleet` can run headless regression tests against deterministic software cores in CI—something physical FPGA hardware cannot easily scale.

## Epistemic Separation

### Verified Facts

- `ares v148` (May 30, 2026) ships 300 commits including N64 CPU/RSP JIT rewrites, a `libco`-threaded PS1 core, macOS Metal default (removing OpenGL on macOS), `SDL 3.4.4`, `librashader 0.10.1` + `slang-shaders`, `MoltenVK 1.4.1`, `libchdr 0.3.0`, `--kiosk`, and manual integer scaling ([ares Releases](https://github.com/ares-emulator/ares/releases)).
- MiSTer FPGA runs on the Terasic `DE10-Nano` (plus clones) with an optional SDRAM add-on required by NES, SNES, PlayStation, and Game Boy cores ([MiSTer Requirements](https://mister-devel.github.io/MkDocs_MiSTer/setup/requirements/)).
- MiSTer's analog output introduces zero frame buffering; over HDMI, `vsync_adjust=2` introduces ~4 scanlines of scaler latency vs. up to ~2 frames for `0`/`1`, and `1000 Hz` USB polling cuts average polling lag from `4 ms` (`125 Hz`) to `0.5 ms` ([MiSTer Lag Explained](https://mister-devel.github.io/MkDocs_MiSTer/advanced/lag/)).
- `jotego/jtcores` supports 1,250+ arcade titles across MiSTer FPGA and Analogue Pocket as of September 2026, with KiCAD schematics and `jtsim` scene simulations ([jotego/jtcores](https://github.com/jotego/jtcores)).
- Libretro's Run-Ahead uses fast save-state roll-forward to eliminate emulator and internal game input latency ([Libretro Run-Ahead Docs](https://docs.libretro.com/guides/runahead/)).

### Vendor / Community Claims

- Enthusiast guides and community reports frequently describe MiSTer HDMI (`vsync_adjust=2` on 120 Hz VRR OLEDs) as indistinguishable in feel from original console hardware, while critics note that individual FPGA cores still contain timing inconsistencies depending on developer rigor.

### Speculation & Open Questions

- Controlled photodiode glass-to-glass latency measurements comparing `ares v148` (Metal/Vulkan on 120 Hz–240 Hz VRR) directly against MiSTer `vsync_adjust=2` on identical test ROMs remain an open empirical benchmark to run if `ROC Arcade` builds a hardware latency rig.

## Primary Citations

- [ares Emulator — GitHub Releases (`v148`)](https://github.com/ares-emulator/ares/releases)
- [MiSTer FPGA Documentation — Hardware Requirements](https://mister-devel.github.io/MkDocs_MiSTer/setup/requirements/)
- [MiSTer FPGA Documentation — Lag Explained](https://mister-devel.github.io/MkDocs_MiSTer/advanced/lag/)
- [Jotego — `jtcores` FPGA Arcade Cores Repository](https://github.com/jotego/jtcores)
- [Libretro Documentation — Run-Ahead Guide](https://docs.libretro.com/guides/runahead/)
