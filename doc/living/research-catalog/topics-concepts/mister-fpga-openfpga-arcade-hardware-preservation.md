# MiSTer FPGA & Analogue Pocket `openFPGA`: Cycle-Accurate Arcade Hardware Preservation

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Overview

Unlike software emulators that serialize a vintage arcade PCB's CPUs, custom sprite blitters, and FM sound chips onto a general-purpose CPU loop, **FPGA recreation** synthesizes the original digital circuits in Verilog/SystemVerilog so every subsystem executes in parallel at hardware clock edges. **MiSTer FPGA** (built around the Terasic **DE10-Nano** Intel Cyclone V SoC and compatible boards like MiSTer Pi) and **Analogue Pocket's `openFPGA`** have transformed arcade hardware preservation into an open, reproducible engineering discipline closely coupled with MAME's ROM documentation.

## Verified Hardware Architecture & Core Engineering

### 1. Platform Comparison: MiSTer FPGA vs. Analogue Pocket (`openFPGA`)

- **MiSTer FPGA (DE10-Nano)**: Uses an Intel **Cyclone V** FPGA paired with an ARM HPS (Linux frontend) plus add-on **SDRAM** (essential for deterministic, low-latency ROM/VRAM access where the HPS DDR3 controller's variable latency breaks cycle-exact arcade bus timing) and analog/HDMI video output ([Best FPGA Consoles 2026](https://www.retrotechlab.com/best-fpga-consoles-for-retro-gaming-in-2025-analogue-pocket-vs-mister-vs-evercade/), [Arcade-Psikyo_MiSTer](https://github.com/MiSTer-devel/Arcade-Psikyo_MiSTer)).
- **Analogue Pocket (`openFPGA`)**: Ships a dual-FPGA handheld architecture exposing **49,000 logic elements (LEs)** on its Altera Cyclone V plus **15,000 LEs** on its Cyclone 10 alongside a `1600×1440` (10× Game Boy) LCD ([Analogue Pocket openFPGA](https://www.reddit.com/r/AnaloguePocket/comments/wb783d/analogue_pocket_gets_futureminded_fpga_cores/), [Best FPGA Consoles 2026](https://www.retrotechlab.com/best-fpga-consoles-for-retro-gaming-in-2025-analogue-pocket-vs-mister-vs-evercade/)).

### 2. Real-World Arcade Core Craft (2026 Example: `Arcade-Psikyo_MiSTer`)

Recent MiSTer arcade core releases (such as the September 2026 68k Psikyo core [MiSTer-devel/Arcade-Psikyo_MiSTer](https://github.com/MiSTer-devel/Arcade-Psikyo_MiSTer)) illustrate the concrete engineering trade-offs of FPGA preservation:

- **MRA Manifests + MAME ROM Compatibility**: Cores ship compiled `.rbf` bitstreams paired with XML **`.mra`** manifests that map standard MAME merged/split ROM sets, DIP switches, and vertical (`ccw`) screen rotation metadata cleanly.
- **Timing Closure & BRAM Budgets**: Fitting complex arcade boards into a Cyclone V requires strict Block RAM (BRAM) and timing-closure discipline—for example, removing a full framebuffer in favor of buffering sprite RAM directly (matching PCB behavior and saving BRAM), extending SDRAM controllers to burst-4 reads, and temporarily disabling HQ2X scalers when closing timing ([Arcade-Psikyo_MiSTer](https://github.com/MiSTer-devel/Arcade-Psikyo_MiSTer)).
- **Hardware A/B Verification**: Core authors instrument real DE10-Nano builds with ISSP probes, OSD overlays, and video capture to A/B-verify every game against MAME and original PCBs.
- **DE10-Nano Ceiling**: 5th-generation 3D systems (N64, Saturn) push the DE10-Nano's logic and memory budgets to the limit—leaving zero room for on-chip debug tools and driving interest in newer, larger FPGAs (e.g., Analogue 3D's Cyclone 10 and next-gen M64 boards) ([Analogue 3D, M64 & Future of FPGA Gaming](https://thememorycore.kit.com/posts/exclusive-analogue-3d-m64-and-the-future-of-fpga-gaming)).

## Relevance to ROC Arcade Catalog (`#28437`)

- **Latency & Presentation Benchmark**: FPGA cores represent the zero-frame-buffer gold standard against which software/Wasm arcade latency ([Latency Ladder](../crosscutting/latency-ladder.md)) and CRT/integer-scaling shaders ([CRT Shaders & Integer Scaling (Starter Draft)](../topics-concepts/crt-shaders-integer-scaling-pixel-art-webgpu.md)) are measured.
- **Declarative `.mra` Metadata Pattern**: Separating immutable ROM hashes/layouts (`.mra`) from runtime cores (`.rbf`) mirrors clean declarative game-catalog manifests for `#28437`.

## Related Catalog Entries

- [CRT Shaders, Integer Scaling & WebGPU Pixel Art (Starter Draft)](../topics-concepts/crt-shaders-integer-scaling-pixel-art-webgpu.md)
- [Latency Ladder](../crosscutting/latency-ladder.md)

## Sources

- [MiSTer-devel/Arcade-Psikyo_MiSTer (GitHub, Sep 2026)](https://github.com/MiSTer-devel/Arcade-Psikyo_MiSTer)
- [The Memory Core — Analogue 3D, M64 & the Future of FPGA Gaming](https://thememorycore.kit.com/posts/exclusive-analogue-3d-m64-and-the-future-of-fpga-gaming)
- [RetroTechLab — Best FPGA Consoles 2026: Analogue Pocket vs MiSTer](https://www.retrotechlab.com/best-fpga-consoles-for-retro-gaming-in-2025-analogue-pocket-vs-mister-vs-evercade/)
