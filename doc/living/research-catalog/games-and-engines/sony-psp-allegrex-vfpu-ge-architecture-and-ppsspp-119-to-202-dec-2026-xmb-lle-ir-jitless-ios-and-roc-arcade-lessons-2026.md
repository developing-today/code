# Sony PSP Hardware Architecture (Allegrex / VFPU / GE) and PPSSPP 1.19–2.0.2 (2025–Dec 2026): Per-Module LLE, XMB, JIT-less IR Emulation, and ROC Arcade Lessons

- **Category:** Games & Engines (Handheld Console Architecture, Emulation, Graphics Pipelines, ROC Arcade `#28437`)
- **Last Verified:** 2027-01-02
- **Primary Upstream Releases & References:**
  - `hrydgard/ppsspp` (`v1.19`–`v2.0.2`, Jun 2025–Dec 22, 2026, GPL-2.0+) — [PPSSPP News Archive](https://www.ppsspp.org/news/archive/), [PPSSPP 1.19 Release Notes](https://www.ppsspp.org/news/release-1.19/), [PPSSPP GitHub Repository](https://github.com/hrydgard/PPSSPP)
  - Sony PlayStation Portable Hardware Architecture — [Rodrigo Copetti: PlayStation Portable Architecture Analysis](https://www.copetti.org/writings/consoles/playstation-portable/), [TyRaNiD: PSP Development Overview (Allegrex / VFPU / GE)](https://www.scribd.com/document/592657341/naked-psp)
  - iOS JIT-less IR Interpreter & Mobile Packaging — [PPSSPP on Apple App Store (iOS/iPadOS/visionOS)](https://apps.apple.com/gy/app/ppsspp-psp-emulator/id6496972903?l=fr-FR&platform=watch)

## Executive Summary

The **Sony PlayStation Portable (PSP)** (2004) combined a custom 32-bit MIPS core (**Allegrex**), a 128-register vector coprocessor (**VFPU**), a second MIPS **Media Engine** (for AVC/Atrac3+ decoding), and a display-list **Graphics Engine (GE)** backed by **2 MB of local eDRAM**—delivering PS2-class 3D visuals in a handheld power envelope.

**PPSSPP** (`GPL-2.0+`), the flagship cross-platform PSP emulator across Android, iOS, visionOS, Windows, Linux, and macOS, underwent a landmark 2025–2026 modernization arc culminating in **`v2.0` (Dec 9, 2026) → `v2.0.2` (Dec 22, 2026)**:

- **Selective Per-Module LLE (`v1.19` → `v2.0`):** Rather than relying purely on brittle High-Level Emulation (HLE) of every Sony OS library, PPSSPP began loading and executing game-shipped modules directly (`scePsmf`, `sceCcc`, expanding into XMB and broader LLE in `v2.0`), eliminating entire classes of game-specific crashes.
- **Hardware Accuracy Breakthroughs (Sep–Oct 2026):** Reverse-engineering advances cracked exact **VFPU math functions** (Sep 24, 2026) and the **PSP GPU's transform and rasterization pipeline** (Oct 2, 2026).
- **JIT-less IR Interpreter & Multi-Backend Portability:** Optimized IR JITs and an IR-cached interpreter (`#22357`, `#22351`, `#22579`, `#22587`) allow PPSSPP to run full-speed on **JIT-restricted platforms like App Store iOS/iPadOS/visionOS** (rendering via MoltenVK/Metal, Vulkan, OpenGL, and D3D11 after retiring D3D9 in `v1.19`).

For **ROC Arcade (`#28437`)** and `developing-today/code`, the PSP/PPSSPP stack illustrates three directly transferable lessons: **display-list command buffers decoupled from VRAM**, **hybrid HLE-plus-LLE compatibility boundaries**, and **cached IR interpreters as a fallback when Wasm/iOS disallow dynamic JIT codegen**.

## 1. Sony PSP Hardware Architecture (Allegrex, VFPU, Media Engine & GE)

### CPU & Vector Math (`Allegrex` + `VFPU`)

- **Allegrex Main CPU:** Custom 32-bit MIPS32R2 core with exclusive "Allegrex Extended Instructions" (min/max, bit-shifts, arithmetic, interrupt control), 32 general-purpose 32-bit registers, a **7-stage pipeline**, **32 KB L1 cache** (16 KB instruction + 16 KB data), and a **cache write-back buffer**. Because the write-back buffer deferred RAM updates until full, multi-processor communication with the GE or Media Engine required explicit software cache flushes—a classic source of subtle emulation/hardware coherency bugs.
- **VFPU (Vector Floating-Point Unit):** Coprocessor featuring **128 × 32-bit registers** dynamically reconfigurable as scalars or `2×2`, `3×3`, and `4×4` matrices for skinning, transforms, and lighting. Its non-IEEE-754 transcendental approximations remained notoriously difficult to match bit-for-bit until PPSSPP's late-2026 VFPU math cracking effort.
- **Media Engine (ME):** A second MIPS core paired with VME and hardware AVC decoding on a dedicated 128-bit Media Engine bus, offloading video and Atrac3+ audio decoding from Allegrex.

### Graphics Engine (`GE`) & Tri-Tier Memory Map

The **Graphics Engine (GE)** operates as a bus-mastering, OpenGL-like fixed-function/T&L rasterizer driven by **in-memory display lists** (supporting DXT compression, CLUT palettes, 2D/3D modes, and hardware Bézier/spline surfaces):

| Memory Tier         | Size                       | Role                                                                                                               |
| ------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **Local eDRAM**     | 2 MB                       | Framebuffer, Z-buffer, and hot texture buffer written directly by GE (only framebuffers strictly must reside here) |
| **Host DDR SDRAM**  | 32 MB (64 MB on PSP-2000+) | CPU working RAM, GE display lists, vertex buffers, textures, and CLUTs fetched via 128-bit System Bus              |
| **Scratchpad SRAM** | 16 KB                      | Ultra-low-latency shared scratchpad accessible by both CPU and GE                                                  |

## 2. PPSSPP `v1.19` → `v2.0.2` Evolution (June 2025 – December 2026)

| Release                 | Date           | Key Technical Milestones                                                                                                                                                                                                                                                                                                                                                               |
| ----------------------- | -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v1.19`–`v1.19.3`**   | Jun–Jul 2025   | Re-engineered `sceAtrac`/`sceSas` audio; built-in **Infrastructure multiplayer** with automatic DNS for community revival servers (`sceNet` + socket remapping); native cross-platform **Dear ImGui `ImDebugger`** (stepping CPU + GPU draw calls); per-module LLE (`scePsmf`, `sceCcc`); final release with D3D9; RISC-V improvements; Android Scoped Storage file I/O optimizations. |
| **`v1.20.1`–`v1.20.4`** | Mar–May 2026   | Portrait mode; dynamically updated & customizable AdHoc server list with live AdHoc status; multitouch OpenGL fixes.                                                                                                                                                                                                                                                                   |
| **Research Milestones** | Sep–Oct 2026   | _Cracking VFPU math functions using AI_ (Sep 24, 2026) and _Cracking the PSP GPU's transform and raster_ (Oct 2, 2026).                                                                                                                                                                                                                                                                |
| **`v2.0.0`–`v2.0.2`**   | Dec 9–22, 2026 | Major `2.0` milestone adding **XMB**, expanded **LLE**, and follow-up fixes (`2.0.1` Dec 16, `2.0.2` Dec 22), while tracking known regressions on UWP, older iOS devices, and AYN Thor/Odin handhelds.                                                                                                                                                                                 |

### Cross-Platform, Android & Licensing Boundaries

- **JIT-less IR Execution:** PPSSPP compiles MIPS bytecode into an internal **Intermediate Representation (IR)** that feeds both native JITs (x86-64, ARM64, RISC-V) and an optimized **IR cache interpreter**—enabling App Store-compliant JIT-less execution on iOS/iPadOS/visionOS.
- **Android Storage & Input Reality:** PPSSPP `v1.19+` explicitly highlighted the overhead of **Android Scoped Storage** for random-access ISO/ZIP reads, requiring specialized file-access batching alongside touch-gliding and separate Android mouse button mapping.
- **License Boundary (`GPL-2.0+`):** PPSSPP is licensed under **GPL-2.0-or-later**; architectural patterns (display lists, IR caching, ImGui CPU/GPU stepping) are directly transferable, while source code cannot be embedded into permissive MIT/Apache-2.0 `developing-today/code` crates without respecting GPL-2.0+ boundaries.

## 3. Actionable Relevance to ROC Arcade (`#28437`) & `developing-today/code`

1. **Display-List Command Buffers for ROC Arcade Hosts:** The PSP GE's clean separation between CPU-authored display lists in host RAM and GPU rasterization into local framebuffer memory mirrors how a **Roc game cartridge** should emit pure, flat render command lists to a Rust `wgpu` host—keeping gameplay deterministic and decoupled from backend GPU state.
2. **Built-In CPU + GPU Draw-Call Stepper (`ImDebugger` Pattern):** Embedding a lightweight, toggleable frame/draw-call inspector directly inside the ROC Arcade host (stepping one cartridge tick and inspecting emitted draw commands) accelerates cartridge debugging across desktop and Android without external capture tools.
3. **JIT-less Fallback Design for iOS / Wasm:** Just as PPSSPP's IR-cached interpreter unlocks App Store iOS without dynamic W^X JIT pages, ROC Arcade's Wasm/bytecode host path should maintain a fast AOT or cached-IR interpreter path for locked mobile runtimes while reserving JITs for desktop/Android where permitted.
4. **Android Scoped Storage & Network Fast-Forward Guards:** Mirror PPSSPP's two practical safeguards in `developing-today/code` Android/netplay work: cache/batch asset reads to avoid Android Scoped Storage SAF latency cliffs, and automatically disable fast-forward/save-state shortcuts whenever multiplayer networking is active to prevent desyncs (`#20311`).

## 4. Related Catalog Entries

- [Atari Lynx (1989) Handheld Architecture: 65SC02, Mikey/Suzy Blitter, MiSTer FPGA & ROC Arcade Lessons](./atari-lynx-1989-handy-handheld-architecture-65sc02-mikey-suzy-sprite-scaling-blitter-variable-refresh-mister-fpga-felix-and-roc-arcade-lessons-2026.md)
- [Bandai WonderSwan Color / SwanCrystal (1999–2002): NEC V30MZ, Dual Orientation & 75 Hz Timing](./bandai-wonderswan-color-swancrystal-1999-2002-handheld-architecture-nec-v30mz-aswan-sphinx-dual-orientation-75hz-mister-fpga-ares-wonderful-toolchain-and-roc-arcade-lessons-2026.md)
- [Capcom CPS-3 Arcade Hardware: SH-2, SIMM Decryption, 59.599 Hz Timing & MiSTer FPGA (2026)](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
- [HBMAME 0.289-8, Native macOS Metal, RetroArch Metal 3D Cores & N2 Bevy Editor (Dec 2026)](./hbmame-0289-8-native-macos-metal-retroarch-metal-3d-cores-and-n2-bevy-editor-014-alpha-dec-2026.md)
- [MAME 0.285–0.289 & FBNeo / Fightcade (2026): C++20, Lua Plugins, CHD Preservation & GGPO Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
- [MiSTer FPGA vs. Software Emulation: Arcade Latency and Cycle Accuracy (2026)](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
