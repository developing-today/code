# Namco System 22 & Super System 22 Arcade Hardware Architecture: 68020, Dual TMS32025 DSPs, Evans & Sutherland TR3, Namco C352 PCM, 59.9 Hz Timing, and ROC Arcade Lessons

- **Lane**: Research Library Lane 1 — Games & Engines
- **Series**: `research-library-lane1-b183-v1` (Refs #20785, #28437)
- **Date**: 2026-12-29
- **Status**: Living arcade hardware & preservation synthesis

## Executive Summary

Co-designed by **Namco** and flight-simulation pioneer **Evans & Sutherland**, **Namco System 22** (limited debut _Sim Drive_, 1992; worldwide breakout _**Ridge Racer**_, 1993) and its 1995 revision **Super System 22** (_Time Crisis_, _Alpine Racer_, _Cyber Cycles_, _Air Combat 22_) defined the first generation of 60 fps texture-mapped, Gouraud-shaded 3D arcade hardware. Sitting directly opposite Sega's Model 1 and Model 2, System 22 replaced System 21's pure-DSP flat-shaded polygon pipeline with the dedicated **Evans & Sutherland TR3** (_Texture Mapping, Real-Time, Real-Visual, Rendering_) chipset—delivering 640x480 progressive 24-bit color at **59.9042 Hz** (~240,000+ textured, Gouraud-shaded quads/sec) with hardware Z-buffering, fog/depth-cueing, translucency, and a 32-channel **Namco C352** PCM audio subsystem.

For **ROC Arcade Catalog (#28437)**, System 22 and Super System 22 offer a textbook blueprint for **decoupled fixed-rate game simulation vs. dedicated 3D geometry/rasterization queues**, **hybrid 3D-scene + 2D-HUD/sprite compositing**, **multi-modal analog/lightgun cabinet input calibration**, and **software-rasterization preservation limits** (MAME's `namcos22.cpp` remains CPU-bound on x86_64 and shows off-by-one texture/mirror inaccuracies).

---

## 1. Hardware Architecture: System 22 (1993) vs. Super System 22 (1995)

System 22 is a multi-PCB stack (Motherboard, CPU board, DSP board, Point/MROM board, Flash ROM board, and Video board). Super System 22 retained software/architectural continuity while consolidating sound control and upgrading 2D sprite rotation/zoom and 3D special effects:

| Subsystem                | Namco System 22 (1992–1993)                                                               | Namco Super System 22 (1995)                               | Architectural Role                                                                                                          |
| :----------------------- | :---------------------------------------------------------------------------------------- | :--------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------- |
| **Main CPU**             | Motorola 68020 @ 24.576 MHz (~7.6 MIPS)                                                   | Motorola 68EC020 @ 24.576 MHz                              | Game logic, physics, input polling, scene-graph submission.                                                                 |
| **Geometry / Math DSPs** | 2× Texas Instruments TMS32025 @ 49.152 MHz (~49.152 MIPS combined; count varies by board) | 2× Texas Instruments TMS320C25 @ 49.152 MHz                | Fixed-point matrix transform, clipping, lighting, PointROM traversal.                                                       |
| **3D Rasterizer**        | Evans & Sutherland **TR3** chipset                                                        | Enhanced Evans & Sutherland **TR3**                        | Texture mapping, Gouraud shading, Z-buffering, depth-cueing/fog, translucency, tiled rendering (~240k+ textured quads/sec). |
| **2D Compositor**        | Namco Custom Video (`C300`, `C304`, `C305` Palette, `C335`): zoom sprites, tilemap, text  | Upgraded 2D sprite layer with hardware **zoom & rotation** | Crisp HUDs, gauges, attract-mode overlays, and billboard effects composited cleanly over 3D output.                         |
| **Display & Timing**     | 640×480 progressive, **59.9042 Hz**, 24-bit true color (16.7M colors)                     | 640×480 progressive, **59.9042 Hz**, 24-bit true color     | Locks arcade motion feel to near-NTSC 60 fps progressive scan.                                                              |
| **Sound CPU**            | 2× Namco C74 (16-bit Mitsubishi M37702) @ 16.384 MHz                                      | 1× Mitsubishi M37710 (16-bit MCU) @ 16.384 MHz             | Audio sequencing, engine pitch modulation, voice triggers, cabinet I/O.                                                     |
| **Sound Chip**           | **Namco C352** @ 16.384 MHz (32 channels, 42 kHz, 8-bit linear & µ-law PCM)               | **Namco C352** @ 16.384 MHz (32 channels, 42 kHz)          | Stereo (standard) or 4-channel Bose surround (deluxe cabinets).                                                             |

### Notable Software Lineage

- **System 22**: _Sim Drive_ (1992, limited Japan), _Ridge Racer_ (1993), _Ace Driver_ (1994), _Ridge Racer 2_ (1994), _Cyber Commando_ (1995), _Rave Racer_ (1995), _Ace Driver: Victory Lap_ (1996).
- **Super System 22**: _Air Combat 22_ (1995), _Alpine Racer_ (1995), _Cyber Cycles_ (1995), _Time Crisis_ (1995), _Prop Cycle_ (1996), _Aqua Jet_ (1996), _Alpine Racer 2_ (1996).
- **Cabinet Economics (Verified Historical Context)**: A twin-seat _Ridge Racer_ unit retailed to US distributors for \$11,995 in 1993, while the _Ridge Racer Full Scale_ deluxe installation (featuring a real Mazda MX-5 Miata shell) cost £150,000 in Europe—illustrating why Namco rapidly followed up with the PlayStation-derived **Namco System 11** for cost-sensitive operators while reserving System 22 / Super System 22 for flagship centerpiece cabinets.

---

## 2. Pipeline Design & Trade-Offs

### 2.1 Why System 22 Beat Early Home Consoles—and Why It Aged Hard

Compared to first-generation 32-bit home consoles (PlayStation 1, Sega Saturn), System 22's Evans & Sutherland TR3 pipeline offered **perspective-correct high-resolution textures**, **hardware Z-buffering**, **24-bit color**, **depth-cueing/fog**, and **locked 640×480 @ 59.9042 Hz** progressive output. In contrast, the PS1 lacked a hardware Z-buffer and perspective correction, forcing integer-snapped affine textures and painter's-algorithm sorting (see our PSn00bSDK / Namco System 11/12 analysis).

The trade-off was **extreme board complexity and fixed-point DSP coupling**:

- **Multi-board fragility**: Six interconnected PCBs (including PointROM and Flash ROM daughterboards) make original hardware expensive to maintain and sensitive to connector oxidation and heat.
- **ROM Regionalization Quirks**: Namco's ROM labeling convention encodes region (`1` = Japan, `2` = World) and software revision (`Rev. A/B/C/D`). In most World sets, only the main program ROM changes to `2` while data/wave ROMs remain `1`—with notable exceptions like _Alpine Racer 2_ (World), which mixes World DATA/WAVE ROMs with one Japanese WAVE ROM.

### 2.2 Dedicated 2D Overlay + 3D Scene Separation

Rather than burning 3D polygon throughput on speedometers, tachometers, timers, or lightgun crosshairs, System 22 keeps a dedicated Namco 2D chipset (`C300`/`C304`/`C305`/`C335`) for crisp, zero-jitter HUD overlays—upgraded in Super System 22 to support hardware sprite rotation and zoom. This clean separation between **world-space 3D rendering** and **screen-space 2D HUD compositing** remains a gold standard for arcade readability.

### 2.3 Multi-Modal Cabinet I/O

System 22 / Super System 22 titles rarely used standard 8-way digital joysticks:

- **Analog Racing / Flight / Ski Controls**: Steering wheels with force feedback, gas/brake pedals, motorcycle lean sensors (_Cyber Cycles_), and ski footrests (_Alpine Racer_).
- **Lightgun + Foot Pedal**: _Time Crisis_ paired a CRT-timed optical gun with a physical cover/reload pedal—an iconic mechanical-timing loop that depends tightly on sub-frame display latency.

---

## 3. Preservation, Emulation & Failure Modes (`namcos22.cpp`)

- **MAME `namcos22.cpp` Status**: System 22 and Super System 22 are preserved primarily through MAME's software-rasterized `namcos22.cpp` driver (also wrapped via `libretro-mame`).
- **Known Emulation Imperfections (Verified)**:
  - Off-by-one-pixel texture mapping inaccuracies.
  - Occasional garbage tiles in attract-mode sequences and polygon rendering glitches.
  - Rear-view mirror reflection artifacts in _Ridge Racer 2_ and _Rave Racer_.
- **CPU Performance Bottleneck & Cross-Platform/Wasm/Android Implications**: Because MAME software-emulates the dual 49.152 MHz TMS320C25 DSPs alongside the custom TR3 rasterizer on the CPU, full-speed 59.9 Hz execution still requires a strong **x86_64** desktop CPU; low-power ARM SBCs (Raspberry Pi/Odroid), mobile Android WebView/Wasm builds, and unaccelerated browser runtimes struggle to hold 59.9 Hz without frame skipping. Unlike 16-bit 2D boards (Namco System 1, Konami GX, Taito F3), **no cycle-accurate MiSTer FPGA core exists** for System 22 due to the Cyclone V LUT/BRAM ceiling against dual DSPs + TR3 + 24-bit Z-buffer bandwidth.

---

## 4. Concrete Lessons for ROC Arcade Catalog (#28437)

1. **Decouple World-Space 3D/Pseudo-3D Passes from Screen-Space 2D HUD Layers**: Mirror System 22's TR3 + Namco 2D chipset split in ROC Arcade hosts (`wgpu`/SDL3): render gameplay into a deterministic fixed-resolution virtual viewport (`640×480` or `320×240` scaled integer/aspect-locked) and composite HUD/telemetry/attract overlays on an independent crisp 2D pass so HUD elements never suffer from 3D depth-fighting or fog bleed.
2. **Treat Analog Deadzones & Pedal/Lightgun Inputs as First-Class Cartridge Metadata**: System 22's analog racing (_Ridge Racer_, _Rave Racer_) and pedal-cover (_Time Crisis_) loops break if analog sensitivity curves or cover-button timings are bolted on ad hoc. Define explicit input-profile schemas (digital arcade stick, analog steer+pedal with configurable deadzone/linearity, pointer/lightgun + cover trigger) in ROC Arcade cartridge manifests so desktop, Android touch/gamepad, and Wasm hosts map controls deterministically.
3. **Lock Simulation to Explicit Rational Refresh Budgets**: Honor exact arcade tick cadence (e.g., 60 Hz fixed timestep decoupled from display VRR) with deterministic fixed-point or bounded-float physics so racing drift arcs and lightgun timing windows stay reproducible across native, Wasm, and Android targets.
4. **Use Audio-Driven Speed & Feedback Cues (`C352` 32-Channel Discipline)**: Namco's 32-channel C352 PCM engine dedicated persistent channels to continuous engine RPM pitch-sweeps, tire-screech layers, and announcer callouts without voice-stealing glitches. ROC Arcade's audio host contract should reserve voice-priority lanes (continuous vehicle/ambient beds vs. transient SFX vs. announcer/music) so high-action frames never drop critical feedback cues.

---

## 5. Related Research in This Catalog

- [Namco System 1 Arcade Hardware Architecture (Triple 6809, CUS117 MMU, YM2151, CUS30)](./namco-system-1-arcade-hardware-architecture-triple-6809-cus117-mmu-ym2151-cus30-60606hz-mirror-flip-jtshouse-fpga-and-roc-arcade-lessons-2026.md)
- [Sega Model 2, Model 3, and NAOMI 3D Arcade Hardware](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
- [Sega Super Scaler (OutRun / X-Board / Y-Board) Arcade Hardware Architecture](./sega-super-scaler-outrun-x-board-y-board-arcade-hardware-dual-triple-68000-road-sprite-asics-segapcm-cannonball-jtoutrun-fpga-and-roc-arcade-lessons-2026.md)
- [Supermodel, Keisho (Sega Model 3) & Lindbergh Loader Preservation](./supermodel-keisho-sega-model-3-and-lindbergh-loader-x86-arcade-preservation-2025-2026-57hz-vrr-cc-by-nc-sa-boundary-and-vs-mame-teknoparrot-for-roc-arcade-2026.md)
- [PSn00bSDK & PlayStation-Derived Arcade Boards (System 573, Namco System 11/12)](./psn00bsdk-playstation-1-homebrew-sdk-fixed-point-gte-unified-vram-dynamic-linker-and-psx-arcade-boards-system-573-namco-11-12-for-roc-arcade-2026.md)
- [PCSX2 2.4–2.8 & Namco System 246 Preservation](./pcsx2-24-to-28-qt6-wayland-gs-shaders-namco-system-246-and-failure-modes-2026.md)
- [RPCS3 & Namco System 357/369 Arcade Preservation](./rpcs3-2025-2026-80pct-playable-namco-system-357-369-arcade-rsx-rearchitecture-and-arm64-atomics-2026.md)
- [Konami System GX Arcade Hardware Architecture & Oct 2026 MiSTer FPGA Core](./konami-system-gx-arcade-hardware-architecture-68ec020-k056832-k055555-k054338-tms57002-59185hz-oct-2026-mister-fpga-and-roc-arcade-lessons-2026.md)

## 6. Primary Sources

- [Arcade Otaku Wiki: Namco System 22 Hardware Specification & Game List](https://wiki.arcadeotaku.com/w/Namco_System_22)
- [Batocera.linux Wiki: Namco System 22 & Super System 22 Emulation, Controls & MAME `namcos22.cpp` Caveats (Feb 2026)](https://wiki.batocera.org/systems:namco22)
- [Namco Wiki: Namco System 22 & Evans & Sutherland TR3 Technical Overview](https://namco.fandom.com/wiki/Namco_System_22)
- [Ridge Racer Wiki: Namco System 22 & Super System 22 Specifications and Cabinet Pricing](https://ridgeracer.fandom.com/wiki/Namco_System_22)
