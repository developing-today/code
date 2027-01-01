---
title: "MAMESTer (2026): Hybrid ARM HPS Software MAME on MiSTer FPGA, ddr3_scan_adapter Native Timing, Cyclone/DrZ80 Validation & ROC Arcade Cabinet Lessons"
slug: mamester-2026-hybrid-hps-software-mame-on-mister-fpga-ddr3-scan-adapter-native-geometry-cyclone-drz80-and-roc-arcade-cabinet-lessons-2026
lane: games-and-engines
status: completed
last_researched_at: 2026-12-31
next_refresh_at: 2027-06-30
refs:
  - "#20785"
  - "#28437"
---

# MAMESTer (2026): Hybrid ARM HPS Software MAME on MiSTer FPGA, `ddr3_scan_adapter` Native Timing & ROC Arcade Cabinet Lessons

## Executive Summary

**MAMESTer** (`gmcnaught/mamester`, hardware-verified on DE10-Nano in Aug–Sep 2026) demonstrates a pragmatic third path for MiSTer FPGA / Cyclone V arcade cabinets alongside cycle-accurate RTL cores: **running software MAME (`mame4all` and `mame2003-plus` via a libretro host) on the Cyclone V's dual-core ARM Cortex-A9 HPS while using the FPGA fabric strictly as a register-programmable native-timing display and audio output backend**. By scanning an HPS-written RGB565 DDR3 double-buffer (`0x3A000000`) through MiSTer's stock `arcade_video` / `video_freak` / `ascal` pipeline (`ddr3_scan_adapter`) and routing ALSA audio through `/dev/MrAudio` -> SPI -> `sys/alsa.sv`, MAMESTer brings native CRT/HDMI geometry, scanlines, and aspect ratios to **288 non-mahjong arcade hardware families** without synthesizing per-game `.rbf` bitstreams or custom audio RTL.

For the **ROC Arcade Program (`#28437`)** and our **SuperStation One / MiSTer Pi** cabinet targets, MAMESTer's open-source engineering notes expose concrete, measured systems patterns—most notably how a **cached staging framebuffer + single `memcpy`** eliminated uncached `/dev/mem` write bottlenecks (`44 -> 79 fps`), how a **register-programmable timing generator** presents **99.5% of drivers at native resolution** with a single RBF, and why a thin **`nv_present.c/h`** hardware abstraction lets native Linux/ARM engines (including a future **ROC Arcade native HPS host**) drive MiSTer's analog CRT and HDMI scaler cleanly.

---

## 1. Architecture: Hybrid HPS Compute + FPGA Video/Audio Output

MAMESTer explicitly positions itself as **not an FPGA hardware recreation**, but rather _"a Linux MAME build that uses the MiSTer FPGA as its display + audio hardware"_ ([`gmcnaught/mamester`](https://github.com/gmcnaught/mamester)):

1. **Pure-Framebuffer Split (`sonic-mania-mister` Lineage)**:
   - The emulated CPU, sound chips, and tile/sprite rasterization run in software on the DE10-Nano's dual-core ARM Cortex-A9 HPS.
   - Each completed frame is written as **RGB565** into a DDR3 double-buffer at physical address **`0x3A000000`**, where a passthrough FPGA reader scans it out.
   - **Why no FPGA 2D-blitter offload?** Unlike `solarus-mister` (which offloads SDL surface compositing to an FPGA blitter) or `maldita.castilla-mister` (which offloads triangle rasterization), MAME renders software bitmaps per frame and is bottlenecked by emulated-CPU execution, which FPGA blitting cannot accelerate.
2. **Single-RBF Register-Programmable Native Timing (`ddr3_scan_adapter`)**:
   - Reusing the `solarus` PR#138 `ddr3_scan_adapter` architecture, the FPGA reader feeds MiSTer's stock `arcade_video` / `video_freak` / `ascal` pipeline.
   - At game launch, the HPS publishes per-driver **H/V geometry, fractional `CE_PIXEL` divider, and aspect ratio** via control registers.
   - Result: **99.5% of drivers present at their native resolution** with full `ascal` scaling, CRT shaders, and scanlines—requiring **zero per-game RBFs** and **zero output-PLL reconfiguration**.
3. **Engine-Agnostic Presentation Contract (`nv_present.c/h`)**:
   - `nv_present.c/h` encapsulates the DDR3 double-buffer swap, timing register publication, and joystick input words.
   - Both `mame4all`'s OSD layer and the `mame2003-plus` libretro host sit as thin clients on top of `nv_present`, decoupling emulation cores from MiSTer-specific mmap/register plumbing.
4. **Zero-RTL Audio Clocking (`/dev/MrAudio`)**:
   - Audio routes through MiSTer's existing ALSA path (`/dev/MrAudio` -> SPI -> `sys/alsa.sv`) with no custom audio RTL.
   - Gameplay uses **blocking ALSA writes** (treating the audio hardware as the authoritative frame-pacing clock), while unthrottled benchmark sweeps switch to non-blocking writes.
5. **Process Lifecycle (`Master_Daemon` + `_handler.sh`)**:
   - Rather than replacing `Main_MiSTer` via a `main=` wrapper (which produced frame-1 wedges in sibling native ports), MAMESTer runs as a child of stock `Main_MiSTer` via `Master_Daemon` + `_handler.sh`.
   - Menu selections land in `/media/fat/config/MAMESTer.s0`, where `game_manager.sh` resolves the setname and launches the selected binary (`MAME_BIN`).

---

## 2. Measured Performance & Failure Modes (DE10-Nano Hardware)

MAMESTer's Stage 8 hardware-measurement sweep (600 frames unthrottled, live DDR3 presentation, live ALSA audio, one representative per family across **288** non-mahjong arcade families not already covered by `_Arcade` MRAs) surfaced three critical low-level findings ([`gmcnaught/mamester`](https://github.com/gmcnaught/mamester)):

| Optimization / Constraint                                                 | Measured Effect / Verdict                                                                                                                | Engineering Root Cause                                                                                                                                                                                                                                                         |
| :------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Cached Staging Frame + `memcpy` vs. Direct `/dev/mem` Halfword Writes** | **_720°_: `44 fps -> 79 fps`** (+79.5%)                                                                                                  | Converting 8bpp palette indices directly halfword-by-halfword into uncached `/dev/mem` DDR3 stalls the Cortex-A9 bus; converting in cached RAM and crossing `/dev/mem` once via burst `memcpy` removes the single largest port bottleneck.                                     |
| **Engine-Specific ARM ASM CPU Cores (`Cyclone` 68000 & `DrZ80`)**         | **`mame2003-plus`**: _Batman_ `70.7 -> 86.6 fps` (+22%); DrZ80 bit-identical across 4 games / 5 Z80s. **`mame4all`**: broken (disabled). | ASM core verdicts do **not** transfer across MAME vintages: `mame4all`'s Cyclone segfaulted on entry for every 68000 driver and DrZ80 crashed in `DrZ80Run`. `mame2003-plus`'s `cyclone_mode=default` is a curated **2,286-entry per-driver whitelist**, not a blanket toggle. |
| **Static "Renders Nothing" Detector Over-Firing**                         | 2 of 2 re-checked drivers were actually running (`MARGINAL`)                                                                             | Automated headless frame-hash sweeps can false-positive on slow boot/POST screens; static counts are upper bounds on breakage until visually or trace-verified.                                                                                                                |

---

## 3. Sibling Hybrid-MiSTer Taxonomy (2026)

| Hybrid MiSTer Architecture                                 | Compute / Render Split                                                             | Strengths                                                                                          | Trade-Offs vs. Pure RTL Core                                                                                           |
| :--------------------------------------------------------- | :--------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------- |
| **Pure Framebuffer (`sonic-mania-mister`, `MAMESTer`)**    | ARM HPS renders full RGB565 frame -> DDR3 -> FPGA `ddr3_scan_adapter` + `ascal`    | Works for any CPU-bound emulator or software renderer; 1 RBF covers 288+ families; native CRT/HDMI | Higher latency than cycle-accurate RTL; bounded by dual Cortex-A9 IPC; audio/video sync relies on ALSA blocking pacing |
| **FPGA 2D Blitter Offload (`solarus-mister`)**             | ARM HPS runs Lua/game logic -> FPGA blitter accelerates SDL 2D surface compositing | Frees Cortex-A9 from fill-rate limits on 2D engines                                                | Requires engine-specific blitter integration; zero benefit for software-rasterized emulators                           |
| **FPGA 3D Rasterizer Offload (`maldita.castilla-mister`)** | ARM HPS runs game logic -> FPGA triangle rasterizer                                | Enables 60 fps 2D/3D hardware-accelerated indie ports on Cyclone V                                 | Custom RTL per graphics API; highest maintenance burden                                                                |
| **Pure FPGA RTL Core (e.g., Jotego `JTFRAME`)**            | Full arcade PCB synthesized in Cyclone V fabric                                    | Cycle-accurate timing, sub-frame CRT latency, zero OS jitter                                       | Months of PCB decapping/RE per board; LUT/BRAM ceiling on Cyclone V                                                    |

---

## 4. Concrete Relevance to `roc-arcade` (`#28437`) & Cabinet Targets

1. **Blueprint for a Native `roc-arcade` Host on SuperStation One / MiSTer Pi**: Instead of writing custom Cyclone V RTL to run ROC Arcade cartridges on MiSTer hardware, a **Linux/ARM ROC Arcade host binary** can adopt MAMESTer's exact `nv_present.c/h` + `ddr3_scan_adapter` + `/dev/MrAudio` contract. A single ROC Arcade `.rbf` bitstream could dynamically present any cartridge's native resolution (160×160, 240×160, 320×224, 496×384) to both **15 kHz/24 kHz analog CRTs** and **HDMI via `ascal`** with zero PLL reconfig.
2. **Mandatory Cached Staging Buffer Rule**: Any ARM/embedded software-rendered ROC Arcade host (MiSTer HPS, Raspberry Pi, or Linux `/dev/fb0` / uncached DMA-BUF targets) must render/palette-convert into **cached CPU memory** and flush to the scanout buffer in a single contiguous `memcpy`, never pixel-by-pixel over uncached mappings.
3. **Audio-Clocked Frame Pacing & Deterministic Benchmark Mode**: Separating blocking audio-clocked pacing (live cabinet play) from non-blocking unthrottled execution (automated 600-frame regression/perf sweeps) mirrors the dual headless/interactive architecture we want for `roc-arcade` CI.
4. **Launcher & Lifecycle Integration**: Pairing `Master_Daemon` + `_handler.sh` with NFC/token launchers (see [Zaparoo Core Custom Launcher Starter](./zaparoo-core-custom-launcher-and-credit-tokens-for-roc-arcade-starter.md)) avoids `Main_MiSTer` frame-1 wedge bugs when launching custom native hosts on MiSTer appliances.

---

## 5. Related Research & Cross-Links

- [SuperStation One & MiSTer Pi (2026): Cyclone V Cost Curve & Dual-Output Arcade](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md)
- [SuperStation One & MiSTer Pi Cabinet Target for ROC Arcade Starter](./superstation-one-and-mister-pi-cabinet-target-for-roc-arcade-starter.md)
- [Jotego `jtcores`, `jtframe`, SuperStation One & Analogue Pocket openFPGA](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)
- [Solarus 2.0–2.1.4 2D ARPG Engine & GPLv3 Boundary for ROC Arcade](./solarus-20-to-214-2025-2026-cpp-lua-2d-arpg-engine-quest-archives-launcher-and-gplv3-boundary-for-roc-arcade-2026.md)
- [Valve `gamescope` 3.16–3.17.1 DRM/KMS Direct Scanout & Cabinet Appliance Failure Modes](./valve-gamescope-316-to-3171-2025-2026-drm-kms-direct-scanout-async-vulkan-compute-vrr-hdr-luts-and-cabinet-appliance-failure-modes-for-roc-arcade-2026.md)
- [Zero Internal Lag Input Pipeline & Preemptive Frames for ROC Arcade](./zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md)
- [WASM-4 64 KB Linear Memory Snapshot Pattern for ROC Arcade](./wasm4-64kb-linear-memory-snapshot-pattern-for-roc-arcade.md)
- [Zaparoo Core Custom Launcher & Credit Tokens for ROC Arcade Starter](./zaparoo-core-custom-launcher-and-credit-tokens-for-roc-arcade-starter.md)

---

## 6. Primary Sources & Citations

- [`gmcnaught/mamester` GitHub Repository (Sep 2026)](https://github.com/gmcnaught/mamester) — verified DE10-Nano hybrid HPS/FPGA architecture, `0x3A000000` DDR3 RGB565 double-buffer, cached staging `memcpy` (`720°` 44 -> 79 fps), `ddr3_scan_adapter` 99.5% native geometry presentation, `nv_present.c/h`, `/dev/MrAudio` ALSA path, `Master_Daemon` + `_handler.sh`, 288-family sweep, and Cyclone/DrZ80 validation (`batman` 70.7 -> 86.6 fps, 2,286-entry whitelist).
- [`gmcnaught/mamester/docs/bench-results-2003plus.md`](https://github.com/gmcnaught/mamester/blob/main/docs/bench-results-2003plus.md) — verified benchmark documentation for `mame2003-plus` threading and `/dev/MrAudio` prefill behavior on MiSTer HPS.
- [GBAtemp MiSTer FPGA 2026 Progress Thread (Aug 2026)](https://gbatemp.net/threads/great-year-for-the-mister-fpga-project-so-far.681255/page-6) — community verification of `gmcnaught/mamester` emergence alongside hybrid ARM/FPGA MiSTer cores in August 2026.
