# Sega Super Scaler Arcade Hardware (`OutRun`, `X-Board`, `Y-Board`): Dual/Triple `68000`, Custom Road & Sprite ASICs, `SegaPCM`, `CannonBall`, `jtoutrun` FPGA, and ROC Arcade Lessons

- **Slug**: `sega-super-scaler-outrun-x-board-y-board-arcade-hardware-dual-triple-68000-road-sprite-asics-segapcm-cannonball-jtoutrun-fpga-and-roc-arcade-lessons-2026`
- **Category**: Games & Engines (`research-library-lane1`)
- **Status**: Completed
- **Last Researched**: `2026-12-30`
- **Next Refresh**: `2027-03-30`
- **Tracking / Refs**: `Refs #20785`, `Refs #28437`
- **Related Catalog Articles**:
  - [`sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md`](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md)
  - [`sega-system-32-and-multi-32-arcade-hardware-architecture-nec-v60-32bit-cpu-ym3438-rf5c68-audio-sprite-scaling-and-roc-arcade-lessons-2026.md`](./sega-system-32-and-multi-32-arcade-hardware-architecture-nec-v60-32bit-cpu-ym3438-rf5c68-audio-sprite-scaling-and-roc-arcade-lessons-2026.md)
  - [`sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md`](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
  - [`jotego-jtcores-1250-titles-jtsim-scenes-and-kicad-pcb-preservation-2026.md`](./jotego-jtcores-1250-titles-jtsim-scenes-and-kicad-pcb-preservation-2026.md)
  - [`retrorecomp-v115-2026-multi-machine-static-recompilation-counted-interpreter-fallback-shared-paths-rollback-netplay-and-gpl-boundary-for-roc-arcade-2026.md`](./retrorecomp-v115-2026-multi-machine-static-recompilation-counted-interpreter-fallback-shared-paths-rollback-netplay-and-gpl-boundary-for-roc-arcade-2026.md)
  - [`mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md`](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [`arcade-input-to-photon-latency-budget-for-roc-arcade.md`](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
  - [`neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md`](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)

## Executive Summary

Between 1985 and 1990, Sega's **Super Scaler** arcade lineage (_Space Harrier_, _OutRun_, _After Burner_, _Thunder Blade_, _Super Monaco GP_, _Galaxy Force II_, _Power Drift_) bridged the gap between 2D tilemap/sprite hardware (`System 16`) and true polygon 3D (`Model 1`/`Model 2`) by pairing **two or three 12.5 MHz Motorola 68000 CPUs** with dedicated hardware sprite-zoom/rotation pipelines, dual scanline road generators, hardware multiply/divide ASICs, and 16-channel stereo `SegaPCM` audio.

In modern preservation and game-engine design (2025–2026), this hardware family offers three distinct engineering reference points for the **ROC Arcade Catalog (`#28437`)**:

1. **Clean hardware separation of simulation, road projection, and sprite scaling**: OutRun's dual-68000 architecture splits game logic from road/horizon/sprite-list rasterization, while `Y-Board` (_Galaxy Force_, _Power Drift_) drops tilemap layers altogether in favor of a pure sprite+bitmap pipeline (prefiguring Neo Geo's sprite-only design).
2. **ROM-data-driven clean-room reimplementation (`CannonBall` / `CannonBall-DX`)**: Chris White's fully commented 68k disassembly and C++ rewrite of _OutRun_ proves how preserving original arcade data tables while decoupling render interpolation (`60 fps` smooth road/sprites over `30/60` hybrid game logic) keeps authentic speed feel without introducing Saturn-port "slow motion" drift.
3. **Cycle-accurate FPGA & static-recompilation preservation (`jtoutrun`, `RetroRecomp`)**: Jotego's `jtoutrun` core (MiSTer FPGA + Analogue Pocket at 48 MHz SDRAM) and late-2026 `RetroRecomp` X-Board/Y-Board support demonstrate deterministic timing, SDRAM clock discipline, and virtual-clock scaling (`381` sprite slots vs. original `96`) as complementary paths to MAME.

---

## 1. Hardware Lineage & Architectural Evolution (Verified)

Sega evolved the Super Scaler platform across four progressive board generations before transitioning to `System 32` (NEC V60) in 1990:

| Generation                           | Flagship Titles                                         | Main CPUs                                                       | Video / Scaler Chipset                                                                                                                                                                                                      | Audio Subsystem                                                                                                       | Resolution & Timing                                                                  |
| ------------------------------------ | ------------------------------------------------------- | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| **Space Harrier / Hang-On** (`1985`) | _Space Harrier_, _Hang-On_                              | `MC68000` + `FD1094` (68000) @ `10 MHz` + `i8751` MCU @ `8 MHz` | Early System 16–derived road + sprite scaler                                                                                                                                                                                | `Z80` @ `4 MHz`, `YM2151` + `SegaPCM` (`834-5670`)                                                                    | `320×224`, ~`60 Hz`                                                                  |
| **OutRun Board** (`1986`)            | _OutRun_, _Super Hang-On_, _Turbo OutRun_               | `2× MC68000` @ `12.5 MHz` (~`4.375 MIPS`)                       | `25.1748 MHz` video board (`837-6064`/`171-5377`): `315-5197` tilemap, `315-5211` sprite scaler, `315-5242` color encoder, `315-5155` road bit extraction, `315-5222` road mixer                                            | `Z80` @ `4 MHz`, `YM2151` @ `4 MHz` (8 FM ch), `SegaPCM (315-5218)` @ `4 MHz` (16 stereo 12-bit PCM ch @ `31.25 kHz`) | `320×224` (`400×262` overscan), **`60.0543 Hz`** V-sync, **30/60 hybrid** frame rate |
| **Sega X-Board** (`1987`)            | _After Burner I/II_, _Thunder Blade_, _Super Monaco GP_ | `FD1094` (68000) + `MC68000` @ `12.5 MHz`                       | **`50 MHz`** Super Scaler chipset: `315-5197` tilemap, `315-5211A` sprite scaler (256 sprites, zoom + rotation), `315-5242` color, `315-5275` road, `315-5278` ROM bank, **`315-5248`** multiplier + **`315-5249`** divider | `Z80` @ `4 MHz`, `YM2151` @ `4 MHz`, `SegaPCM (315-5218)`                                                             | `320×224`, `59.6368`–`60 Hz`, **60 fps** native                                      |
| **Sega Y-Board** (`1988`)            | _Galaxy Force I/II_, _Power Drift_, _Rail Chase_        | **`3× MC68000`** @ `12.5 MHz` (~`6.563 MIPS`)                   | **No tilemap layers** — single bitmap background + dedicated sprite scaling & rotation hardware (4bpp sprites → 16→512 indirection palette)                                                                                 | `Z80` @ `4 MHz`, `YM2151` @ `4 MHz`, `SegaPCM`                                                                        | `320×224`, ~`60 Hz`                                                                  |

### 1.1 OutRun's Dual-Road & Framebuffered Sprite Pipeline (Verified)

- **Graphical planes**: 2 System 16B–compatible tilemap layers (row & column parallax scrolling), 1 text overlay, 1 hardware-scaled sprite plane (framebuffered, up to **128 sprites per frame**, 16 colors/sprite, translucent shadows), and **1 dual-road plane** capable of rendering **two independent 512×256 tiled bitmap roads simultaneously** (critical for OutRun's signature branching forks).
- **Pixel fill-rate budget**: Clocked at `25.1748 MHz` over `262` scanlines (`60.0543 Hz`), the sprite rasterizer budget is **`419,199` sprite pixels/texels per refresh** (`1,600` sprite texels per scanline across up to `128` sprites/scanline). Exceeding the per-scanline texel budget causes deterministic hardware sprite dropout—a natural bounding invariant rather than unbounded frame-time spikes.
- **Color architecture**: `98,304`-color master palette (`315-5242` encoder) with up to `12,288` colors on screen on OutRun (`24,576` on X-Board), enabling smooth sunset/horizon gradients and translucent road/car shadows without true alpha blending.

### 1.2 X-Board Math Coprocessors & Y-Board Sprite-Only Paradigm (Verified)

- **X-Board** doubled the video clock to `50 MHz`, added hardware rotation alongside scaling (`315-5211A`, up to 256 sprites), and added dedicated **`315-5248` multiplier** and **`315-5249` divider** ASICs so the dual 68000s could project 3D flight/racing coordinates at a full `60 fps`.
- **Y-Board** added a **third 12.5 MHz 68000** and eliminated tilemaps entirely—rendering every track segment, kart, tunnel, and enemy as a scaled/rotated sprite over a single bitmap background plane. This prefigured SNK's Neo Geo (1990) sprite-only architecture and proved that a unified scaled-sprite list can represent pseudo-3D worlds cleanly when backed by sufficient bus bandwidth.

### 1.3 Audio & Cabinet I/O (Verified)

- **`YM2151` (OPM) + `SegaPCM (315-5218)`**: Pairing 8-channel FM synthesis with 16-channel stereo 12-bit PCM at `31.25 kHz` gave Super Scaler titles iconic stereo music (_Magical Sound Shower_, _Passing Breeze_, _Splash Wave_) plus layered engine/tire/voice SFX offloaded entirely to a dedicated `4 MHz` Z80.
- **Analog steering & hydraulic/crank FFB**: As documented in Chris White's hardware notes, OutRun's steering wheel is a center-sprung potentiometer completely separate from the force-feedback mechanism (which on upright/non-cockpit cabinets drives a piston crank arm via a one-way motor, whereas deluxe hydraulic cabinets tilt the seat).

---

## 2. Preservation & Modern Reimplementation Landscape (2025–2026)

### 2.1 `CannonBall` & `CannonBall-DX` (ROM-Data-Driven C++ Engine, Verified)

- **`djyt/cannonball`** (and its active **`Endprodukt/cannonball-dx`** fork tracked in late-2026 gaming distros) reimplements OutRun's dual-68000 game logic and Super Scaler video/road/audio pipeline in portable C++ using the user's original MAME OutRun ROM set for graphics, level splines, and PCM/FM audio data.
- **Solving the 30/60 Hybrid Timing Problem**: Original OutRun updates game logic at a **30/60 hybrid** cadence (30 Hz road/sprite updates on a `60.0543 Hz` CRT). Naive 60 fps console ports (e.g., Sega Saturn's 60 fps mode) felt oddly slow because timing constants were altered naively; `CannonBall` decouples 60 fps interpolation from the original 30 Hz physics ticks while adding 16:9 widescreen, optional bug fixes, and `libretro` core packaging.

### 2.2 Jotego `jtoutrun` FPGA Core (MiSTer & Analogue Pocket, Verified)

- Jotego's **`jtoutrun`** core in `jotego/jtcores` implements the OutRun / Super Hang-On / Turbo OutRun hardware in Verilog for MiSTer FPGA and Analogue Pocket (restored to Analogue Pocket in Jotego's September 2025/2026 service releases).
- **Engineering constraint**: `jtoutrun` runs its SDRAM controller at **`48 MHz`** (verified in `jotego/jtcores#605`) to meet static timing analysis (STA) on Cyclone V FPGAs while serving dual-68000 + tilemap + dual-road + sprite ROM bandwidth. Early Analogue Pocket firmware 1.2 surfaced framework reset bugs (`jotego/jtcores#453`, resolved by Sep 2024), underscoring why FPGA cores need deterministic reset-state contracts.

### 2.3 `RetroRecomp` X-Board / Y-Board Support (Late 2026, Verified)

- As of December 2026, `RetroRecomp` supports Sega X-Board and Y-Board titles (_Power Drift_, _Rail Chase_), optionally doubling the virtual 68000 clock and expanding the sprite table from `96` to `381` entries—demonstrating how static binary recompilation can lift original hardware sprite limits while retaining deterministic 68k gameplay logic.

---

## 3. Failure Modes, Trade-offs & Verification Posture

1. **Non-integer refresh rate (`60.0543 Hz` / `59.6368 Hz`) vs. fixed 60.000 Hz displays**: Running `60.0543 Hz` content on a fixed `60.000 Hz` panel without VRR or audio-rate resampling causes periodic frame skips or audio buffer underruns every ~18.4 seconds.
2. **FD1094 battery-backed suicide encryption**: Early _Space Harrier_ and _X-Board_ PCBs used Hitachi `FD1094` encrypted 68000s whose battery failure permanently erases decryption keys; modern preservation relies on decrypted ROM sets or MAME/FPGA key tables.
3. **Dual/triple-CPU shared-RAM synchronization**: Emulating 2–3 12.5 MHz 68000s requires tight interleaving (sub-scanline sync slices) so road-split and sprite-buffer handoffs do not tear or race; loose frame-level interleaving causes road flicker and desynced collision.
4. **Distinguishing verified facts vs. open questions**:
   - _Verified_: CPU counts/clocks (`2×`/`3× MC68000 @ 12.5 MHz`), OutRun `25.1748 MHz` video clock (`60.0543 Hz`, `419,199` sprite texels/refresh), `315-5218` SegaPCM (`16` stereo 12-bit channels @ `31.25 kHz`), `jtoutrun` `48 MHz` SDRAM STA constraint, `CannonBall`/`CannonBall-DX` 30/60 hybrid interpolation, and `RetroRecomp` Y-Board `96`→`381` sprite expansion.
   - _Unverified locally_: Exact per-core input-to-photon latency delta between `jtoutrun` (MiSTer), `CannonBall-DX` (SDL3/Vulkan), and MAME `0.289` on VRR displays.

---

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm (`Launchpad` / Browser Arcade)**: A `CannonBall`-style pseudo-3D Super Scaler renderer is remarkably Wasm-friendly—a fixed-point scanline road buffer (`320×224` or widescreen `426×240`) + depth-sorted scaled sprite list needs zero 3D GPU geometry shaders, runs deterministically in software or a single 2D `wgpu`/WebGPU textured-quad pass, and stays well inside a `< 2 MB` Wasm payload.
- **Android (`id`)**: Analog steering + progressive throttle/brake map cleanly to Android gamepads (left stick + analog triggers) or tilt/touch zones, and keeping the renderer on a fixed-point software road + instanced 2D sprite batch avoids mobile Vulkan/GLES3 shader compilation stutter entirely.
- **Deterministic Rollback Netplay**: Separating the 30 Hz (or 60 Hz) fixed-point simulation state from the interpolated 60/120 Hz road+sprite render pass makes state snapshots tiny (a few KB of vehicle/road/sprite structs), ideal for `GGRS` rollback netplay on head-to-head arcade racers.

---

## 5. Concrete Relevance & Actionable Ideas for ROC Arcade Catalog (`#28437`)

1. **Add a _Super Scaler_ pseudo-3D racer archetype to `doc/roc-arcade-program/`**: A pure-Roc fixed-point road-spline + depth-sorted scaled-sprite engine (`320×224` logical or 16:9 widescreen) requires only a thin host `draw_scaled_sprite` + `draw_scanline_strip` ABI—no 3D mesh loader, no depth-buffer precision bugs, and 100% deterministic replays across x86_64, ARM64, Android, and Wasm.
2. **Adopt `CannonBall`'s decoupled simulation-vs-interpolation contract**: Keep fixed-point simulation ticks deterministic (`30 Hz` or `60 Hz` integer substeps) while letting the host interpolate road Z-offset and sprite scale smoothly up to `120 Hz` / VRR without altering perceived speed.
3. **Model explicit per-frame sprite & scanline budgets in cartridge manifests**: Like OutRun's `128` sprites / `419,199` texels per frame, enforce deterministic sprite-pool caps in ROC Arcade cartridges so worst-case scenes degrade predictably instead of spiking GC or frame times.
4. **Separate analog steering from FFB/haptics in the ROC Arcade input ABI**: Mirror OutRun's clean separation of normalized analog input axes (`[-1.0, 1.0]` / fixed-point `i16`) from fire-and-forget haptic/rumble events so cartridges remain playable across keyboards, gamepads, Android touch, and cabinet wheels.

---

## 6. Primary Sources & Citations

- SegaSonic Database — _List of Sega arcade system boards_ (OutRun, X-Board, Y-Board, Space Harrier, System 16B/24/32 verified specs & clocks): https://sonicfamily.fandom.com/wiki/List_of_Sega_arcade_system_boards
- HFS-DB — _Sega Y-Board hardware specifications_ (`3× MC68000 @ 12.5 MHz`, sprite-only no-tilemap architecture, _Galaxy Force_/_Power Drift_): https://db.hfsplay.fr/systems/76557-sega-y-board?lang=en
- Chris White (Reassembler) — _Emulation & Decompilation: OutRun 68k, 30/60 hybrid pacing, and cabinet wheel/FFB hardware notes_: http://reassembler.blogspot.com/2013/03/more-data-hacking.html
- `distrobox-gaming` sources catalog (Dec 26, 2026) — `Endprodukt/cannonball-dx` OutRun engine & `Rad Mobile` System 32 notes: https://github.com/akitaonrails/distrobox-gaming/blob/master/docs/sources.md
- `RetroRecomp` Controls & Hardware Docs (Dec 18, 2026) — Sega X-Board & Y-Board virtual 68000 clock and `96`→`381` sprite expansion: https://github.com/ArthurReboulSalze/RetroRecomp/blob/main/docs/CONTROLS.md
- Jotego Patreon Sitemap — `jtoutrun` / _OutRun_ / _Super Hang-On_ / _Turbo OutRun_ MiSTer & Analogue Pocket FPGA core releases (2024–2026): https://www.patreon.com/cw/jotego/sitemap
- `jotego/jtcores` Issue `#605` (_`JTOUTRUN` 48 MHz SDRAM STA timing constraint_): https://github.com/jotego/jtcores/issues/605
- `jotego/jtcores` Issue `#453` (_`JTOUTRUN` Analogue Pocket reset framework fix_): https://github.com/jotego/jtcores/issues/453
- Arcade Hacker — _Deconstructing Sega's System 16 Security (Part 1)_ (`315-5196`/`315-5197` chipset & `FD1094` context): http://arcadehacker.blogspot.com/2019/10/deconstructing-sega-system16-security-part1.html
