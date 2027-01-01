# GCE Vectrex (1982) Vector Console Architecture: Motorola 6809A, MOS 6522 VIA, MC1408 DAC Integrator Pipeline, Exec BIOS, Oct 2026 MiSTer FPGA 125 MHz Renderer, PiTrex / RP2350 Smart Cartridges & ROC Arcade Lessons

- **Lane**: Research Library Lane 1 — Games & Engines
- **Category**: Retro & Modern Arcade / Console Hardware, Vector Display Pipelines, FPGA Preservation & Smart-Cartridge Host ABIs
- **Status**: Completed (`2026-12-30`)
- **Last Researched**: `2026-12-30`
- **Next Refresh**: `2027-06-30`
- **Related Issues / Epics**: `Refs #20785`, `Refs #28437`
- **Related Catalog Articles**:
  - [Atari Vector Arcade Hardware (DVG/AVG), AM2901 Mathbox, POKEY & MiSTer FPGA](./atari-vector-arcade-hardware-dvg-avg-asteroids-tempest-battlezone-star-wars-am2901-mathbox-pokey-usb-dvg-mister-fpga-and-roc-arcade-lessons-2026.md)
  - [MiSTer FPGA vs. Software Emulation: Arcade Latency and Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
  - [MiSTer PICO-8 Hybrid FPGA Core (2026): ARM HPS, Native 256x224 CRT & CI Manifest Guardrails](./mister-pico-8-hybrid-fpga-core-2026-zepto8-arm-hps-native-256x224-crt-ddr3-dcfifo-audio-inp-replay-and-ci-manifest-guardrails-for-roc-arcade-2026.md)
  - [Arduboy FX and Thumby Color (RP2350) Ultra-Constrained Flash Cartridge Contracts](./arduboy-fx-and-thumby-color-rp2350-ultra-constrained-flash-cartridge-and-micro-handheld-contracts-2026.md)
  - [Namco System 1 Arcade Hardware Architecture (Triple 6809, CUS117 MMU, 60.606 Hz)](./namco-system-1-arcade-hardware-architecture-triple-6809-cus117-mmu-ym2151-cus30-60606hz-mirror-flip-jtshouse-fpga-and-roc-arcade-lessons-2026.md)
  - [MAME 0.285–0.289 & FBNeo/Fightcade Preservation & Lua Plugins](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [Rive, dotLottie & ThorVG Interactive Vector Runtimes for ROC Arcade & Launchpad](./rive-258-animascript-wasm-renderer-vs-dotlottie-rs-0161-and-thorvg-10-114-interactive-vector-runtimes-for-roc-arcade-and-launchpad-2026.md)

---

## 1. Executive Summary

The **GCE / Milton Bradley Vectrex (1982)** is the only mass-market home video game console ever shipped with a built-in monochrome XY vector CRT (9-inch vertical orientation) and interchangeable translucent color overlays. Engineered by Smith Engineering (Jay Smith, Mike Purvis, John Ross, Gerry Karr, John Hall) for General Consumer Electronics (GCE), it occupies a distinct third point in early vector hardware design space alongside Atari's dedicated DVG/AVG vector state machines and Cinematronics' custom 12-bit TTL CCPU: **the Vectrex has no dedicated vector coprocessor or display-list RAM**. Instead, its **Motorola MC68A09 (1.5 MHz)** drives a single **8-bit MC1408 (DAC0808) DAC** through a **MOS 6522 VIA**, a **CD4052 analog multiplexer**, sample-and-hold circuits, and analog X/Y integrators directly in software, backed by an **8 KiB Exec BIOS ROM** (including built-in _Mine Storm_) and **1 KiB SRAM**.

Four decades later, 2025–2026 saw two major architectural milestones in the Vectrex ecosystem that directly inform **ROC Arcade (`doc/roc-arcade-program/`, `#28437`)** and our broader platform (`id`, `launchpad`, `fleet`, `super`):

1. **October 2026 MiSTer FPGA Vectrex Core Rewrite (`MiSTer-devel/Vectrex_MiSTer` / `Videodr0me`)**: Replaced the legacy rasterized core with a cycle-accurate MC6809 + phase-locked 6522 VIA + **12 MHz sampled analog DAC/mux/integrator/Q301 RAMP model** paired with a **125 MHz tile/DDRAM vector renderer** supporting native 1080p/720p/480p/480i/240p (plus optional 720p@120 Hz), alpha-channel `.art` overlay packages (replacing `.ovr`), calibrated beam dwell energy, 4-bank 256 KiB flash cartridge saves (_Vectorblade v1.13_, _Telengard v1.03_), and SP0256-AL2 VecVoice speech synthesis.
2. **December 2026 Vectrex Studio SDK & RP2350 Smart-Cartridge Bus Mastering (`vectrexstudio.com`, UVMC2 / PiTrex)**: Demonstrates how modern bare-metal ARM hosts (**RP2350 dual Cortex-M33 @ 150 MHz**, 496 KiB usable SRAM, or Raspberry Pi Zero via **PiTrex**) permanently assert `/HALT` on the 6809 and act as a deterministic bus master on the 1.5 MHz `~E` clock using a **dual-core recorded 24-bit VIA command list** (`3 bytes/cmd`, PIO + DMA streaming) capped by the hard physical ceiling of **30,000 bus cycles per 50 Hz frame**.

For **ROC Arcade**, the Vectrex architecture teaches concrete contract lessons: explicit frame-time budgets (`30,000` cycles = `20 ms`), zero-drift periodic recalibration, command-list separation between game logic (producer) and hardware/renderer replay (consumer), explicit analog/overlay presentation metadata separated from pure simulation, and clear legal/licensing boundaries for royalty-free homebrew ecosystems.

---

## 2. Historical & Architectural Evolution

- **1982–1984 Commercial Run**: Conceived by Mike Purvis and John Ross at Western Technologies / Smith Engineering and released by GCE in November 1982 (later acquired by Milton Bradley in 1983, discontinued 1984). Because CRT deflection yokes and DACs were expensive, Smith Engineering eliminated all framebuffer RAM and dedicated vector state machines, multiplexing **one 8-bit DAC (MC1408 / DAC0808)** across four analog targets: Y-axis integrator rate, X-axis offset/rate, Z-axis beam brightness (intensity), and direct-DAC sound/speech output.
- **Royalty-Free Preservation Milestone (Verified Fact)**: Jay Smith (head of Smith Engineering) explicitly permitted fee- and royalty-free non-commercial hardware and software development and not-for-profit duplication of original Vectrex software ([Scopetrex — Michael Engel](https://multicores.org/blog/scopetrex.html)). This created an unusually open 40-year homebrew and hardware-clone ecosystem (including TubeTime's **Scopetrex** PCB clone, **VecFever**, **PiTrex**, **UVMC2**, and **Vide**).
- **2020–2026 Modern Era**:
  - **Vide IDE** (Malban, Java-based cycle-accurate emulator, assembler, C toolchain integration, debugger; latest `Vide.jar` build July 14, 2026; [Vectrex Blog](http://vide.malban.de/download)).
  - **PiTrex** (`gtoal/pitrex`, `malbanGit/pitrex-baremetal`): Open-hardware Raspberry Pi Zero cartridge adapter that halts the 6809 and drives the VIA directly, enabling bare-metal Vectrex games and vector arcade ports (AAE, Cinematronics, Lunar Lander) on the original CRT.
  - **Vectrex Studio SDK & UVMC2 (Dec 2026)**: RP2350-based Ultimate Vectrex Multicart 2 (`.um2` images) and VPy/C SDK providing a 3-layer stack (`libvpy` → backend-neutral `vectrexInterface.h` for desktop/WASM/hardware → `uvm2_*.h` RP2350 PIO+DMA runtime; [Vectrex Studio SDK](https://www.vectrexstudio.com/sdk/overview)).
  - **MiSTer FPGA Overhaul (Oct–Nov 2026)**: `MiSTer-devel/Vectrex_MiSTer` (PR #16 by `Videodr0me`, built on Dar's DE10-Lite core, Sorgelig's port, Greg Miller's MC6809, Gideon Zweijtzer's 6522 VIA, and Jose Tejada's JT49) plus `z00p`'s experimental PiTrex/UVMC2 DE10-Nano ARM fork and `Jokippo/Vectrex_MiSTer_XYZ` for direct analog XYZ-over-RGB + OPL811-OC lightpen output ([MiSTer-devel/Vectrex_MiSTer](https://github.com/MiSTer-devel/Vectrex_MiSTer), [Jokippo/Vectrex_MiSTer_XYZ](https://github.com/Jokippo/Vectrex_MiSTer_XYZ)).

---

## 3. Hardware Architecture & Memory Map

### 3.1 Core Subsystems (Verified against MiSTer RTL & Vide / Vectrex Studio Docs)

| Subsystem            | Original 1982 Hardware                                                                    | Architectural Role & Quirks                                                                                                                                                                                                                                                                                                                                           |
| -------------------- | ----------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **CPU**              | Motorola MC68A09 @ **1.5 MHz** (big-endian)                                               | 1 bus cycle = **666.7 ns**; Direct Page (`DP`) register set to `$C8` (BIOS RAM) or `$D0` (VIA) for fast 2-byte zero-page access.                                                                                                                                                                                                                                      |
| **I/O & Timing**     | MOS **6522 VIA** (little-endian!)                                                         | Mapped at `$D000–$D00F` (shadowed 128× across `$D000–$D7FF`). Port A drives DAC & PSG data; Port B drives CD4052 mux select, `/RAMP`, and PSG BC1/BDIR; **Timer 1** controls vector ramp duration (scale factor); **Timer 2** paces the 50 Hz frame (`30,000` cycles); **Shift Register (SR)** modulates beam blanking/patterns; **PCR** drives `/ZERO` and `/BLANK`. |
| **Vector Generator** | Single 8-bit **MC1408 (DAC0808)** + **CD4052** analog mux + S/H + X/Y integrators         | Single DAC multiplexed across Y integrator, X offset, Z intensity, and audio. Beam moves linearly at rate `(Vx, Vy)` while `/RAMP` is active for `T1` cycles. No framebuffer; screen fades unless redrawn every frame.                                                                                                                                                |
| **Sound & Speech**   | **AY-3-8912** PSG (3 tone + 1 noise + 8-bit I/O port) + direct MC1408 DAC audio           | PSG accessed indirectly via VIA Port A/B (not directly memory-mapped); PSG Port A also reads the 4 controller buttons per port and optional **SP0256-AL2 VecVoice** serial speech accessory on Port 2.                                                                                                                                                                |
| **Memory**           | **1 KiB SRAM** (`$C800–$CBFF`, shadowed to `$CFFF`), **8 KiB System ROM** (`$E000–$FFFF`) | `$C800–$C87F` & `$CBEA–$CBFE` reserved for BIOS housekeeping/stack/vectors; `$C880–$CBEA` (~874 bytes) free for game state. `$E000–$EFFF` holds built-in _Mine Storm_; `$F000–$FFFF` holds Exec BIOS routines.                                                                                                                                                        |
| **Cartridge Slot**   | 32 KiB flat ROM window (`$0000–$7FFF`) + `PB6` bank line + `/HALT` + `~E`                 | Modern homebrew extends via 64 KiB `PB6` banking, 256 KiB 4-bank flash (_Vectorblade_, _Telengard_), UNI/O or I2C serial EEPROMs, or `/HALT` bus-mastering ARM cartridges (PiTrex, UVMC2).                                                                                                                                                                            |
| **Display & Input**  | Built-in 9" monochrome XY CRT + color overlays; 2 analog joysticks + 4 buttons each       | Signed Cartesian origin `(0, 0)` at screen center (`-128..+127`). Analog stick axes read via successive approximation comparing DAC output against joystick pot voltages through VIA comparator.                                                                                                                                                                      |

### 3.2 Canonical Memory Map & Endianness Trap

From Malban's [Vectrex Tutorial II](http://vide.malban.de/help/vectrex-tutorial-ii) (note: some secondary tutorials mistakenly list AY-3-8912 at `$C800` or RAM at `$C000`—always cross-check against hardware schematics and Vide/MAME):

- `$0000–$7FFF`: Cartridge ROM space (32 KiB flat window; bank-switched via VIA `PB6` on 64 KiB+ carts).
- `$8000–$C7FF`: Unmapped.
- `$C800–$CFFF`: **1 KiB SRAM** (`$C800–$CBFF`, shadowed twice). `$C880–$CBEA` is programmer-usable RAM; `$CBEA` is system stack base; `$CBEB–$CBFF` hold RAM interrupt vectors.
- `$D000–$D7FF`: **MOS 6522 VIA** (16 registers shadowed 128 times).
- `$D800–$DFFF`: **Dual-select hazard** — both RAM and 6522 VIA are selected on access; must never be touched.
- `$E000–$EFFF`: Built-in _Mine Storm_ ROM (4 KiB; Rev 1 BIOS had a notorious wave 13 bug fixed in Rev 3 / _Mine Storm II_).
- `$F000–$FFFF`: **Exec BIOS ROM** (4 KiB of shared drawing, math, sound, input, and calibration routines + 6809 hardware vectors).

**Endianness Hazard**: The Motorola 6809 is **big-endian**, while the MOS 6522 VIA is **little-endian**. Writing the 50 Hz frame period (`30,000` = `$7530`) into BIOS refresh variable `Vec_Rfrsh` (`$C83D` low, `$C83E` high) requires byte-swapped `LDD #$3075; STD Vec_Rfrsh` ([Vide Tutorial II](http://vide.malban.de/help/vectrex-tutorial-ii)).

---

## 4. Vector Generation, Timing Budget & Failure Modes

### 4.1 The 30,000-Cycle Frame Law & Analog Drift

Because the MC68A09 bus clock `E` runs at **1.5 MHz** (`666.7 ns` per cycle), a flicker-free **50 Hz** display allows **exactly 30,000 bus cycles per frame** for game logic, audio updates, input polling, and every vector move/draw. Calling `Wait_Recal` (`$F192`) once per frame waits for VIA Timer 2 to expire and then executes an analog recalibration pulse (briefly overdriving and zeroing the X/Y integrators) to cancel capacitor charge history and thermal drift.

**Physical failure modes unique to analog CPU-driven vectors**:

1. **Integrator Drift ("Sliding Picture")**: Holding a beam position without periodic `/ZERO` causes analog drift (measured on real hardware at several centimeters per 10,000 cycles; [Vide Tutorial II](http://vide.malban.de/help/vectrex-tutorial-ii)). Conversely, re-zeroing too often burns cycles on blanked jumps.
2. **Chained vs. Unchained Stroke Cost (Measured on Hardware, Dec 2026)**: Vectrex Studio's hardware measurements ([Drawing · SDK](https://www.vectrexstudio.com/sdk/drawing)) show that a **chained stroke** costs **6 VIA commands** (`>= 32` bus cycles plus ramp wait) regardless of length, whereas a stroke requiring a **blanked jump** costs **14–21 commands** (**2.4×–3× the bus cycles**), and a brightness change adds 3 writes. Real frames average ~13 commands per segment. Thus **stroke count and discontinuity dominate frame budget, not stroke length**.
3. **Mid-Frame Input Reads Corrupt Integrators**: Because VIA reads turn the data bus around mid-cycle and disturb the sample-and-hold/integrator path, Vectrex Studio measured that removing mid-frame reads dropped stray bright vectors from **4–5 per frame to 1** ([Input · SDK](https://www.vectrexstudio.com/sdk/input)). All input polling must occur between frames while `/ZERO` clamps the beam at center and `/RAMP` is held off.
4. **6522 VIA Timing & "Buzz" vs. "No-Buzz" Hardware Revisions**: Early Vectrex units ("Buzz" revisions) have distinct audio-ground crosstalk and slightly different VIA/integrator settling characteristics compared to later "No-Buzz" units. Modern homebrew (_Vectorblade_, _Telengard_) ships explicit **hardware-model calibration menus** ("Buzz" is the calibrated reference model for the Oct 2026 MiSTer FPGA core, minus the physical audio hum).
5. **Bus Phase Sensitivity on `/HALT` Smart Cartridges**: On the 6800/6809 bus, address/CS/RW must change during `E LOW`, stay stable through `E HIGH`, and latch on `E FALL` (`~E` rising edge on cartridge pin 12). Vectrex Studio measured that a setup-time violation degrades gracefully, whereas a **phase violation produces a black screen** ([The Hardware · SDK](https://www.vectrexstudio.com/sdk/hardware)).
6. **PSRAM XIP Cache Aliasing Trap (UVMC2 / RP2350)**: On RP2350 smart cartridges with 8 MiB QSPI PSRAM mapped at `0x11000000`, writes are silently discarded unless the XIP window is marked writable, and the 16 KiB XIP cache causes naive write-then-readback checks to falsely pass on hot buffers unless verified through the **uncached alias `0x15000000`**; timing-critical command lists must remain in internal SRAM (`~496 KiB` ceiling; [The Hardware · SDK](https://www.vectrexstudio.com/sdk/hardware)).

### 4.2 Vector Architecture Comparison (Completing the Hardware Trilogy)

| Dimension                  | Atari DVG / AVG (1979–1983)                              | Cinematronics CCPU (1977–1982)                               | GCE Vectrex (1982)                                                                |
| -------------------------- | -------------------------------------------------------- | ------------------------------------------------------------ | --------------------------------------------------------------------------------- |
| **Vector Engine**          | Dedicated state machine reading vector RAM display lists | Custom 12-bit TTL CPU directly pulsing analog XY integrators | Commodity 8-bit **MC68A09** bit-banging **6522 VIA + 1× MC1408 DAC + CD4052 mux** |
| **Refresh Cadence**        | Variable/40–60 Hz (DVG/AVG halt & go)                    | Fixed **38 Hz** (`PROCEED` loop)                             | Software-paced **50 Hz** (`30,000` cycles via VIA T2 `Wait_Recal`)                |
| **Color Strategy**         | Monochrome (DVG) → RGB beam (AVG, Tempest/Star Wars)     | Monochrome → CineColor / color wheel                         | Monochrome 9" CRT + **physical translucent `.art` color overlays**                |
| **Shared System BIOS**     | None (bare metal per game)                               | None (bare metal per game)                                   | **8 KiB Exec BIOS** (`$F000–$FFFF`) + built-in _Mine Storm_                       |
| **2026 FPGA / Smart-Cart** | MiSTer cores + USB-DVG                                   | Oct–Dec 2026 MiSTer FPGA cores                               | **Oct 2026 MiSTer 125 MHz renderer** + **RP2350 UVMC2 / PiTrex**                  |

---

## 5. Current State (2025–2026 Ecosystem, Benchmarks & Licensing)

- **MiSTer FPGA Core (`MiSTer-devel/Vectrex_MiSTer`, Oct–Nov 2026)**:
  - **Architecture**: Cycle-accurate MC6809 (corrected NMI arming, reset interrupt state, `SEX` flags) + phase-locked 6522 VIA (Timer 1, SR, CB2 blanking, interrupt readback) + **12 MHz sampled analog DAC/mux/integrator/Q301 RAMP model** + **125 MHz tile/DDRAM renderer** (requires >= 32 MB MiSTer SDRAM).
  - **Output Modes**: Native **1080p, 720p (60 Hz or optional 120 Hz), 480p (31 kHz), 480i/240p (15 kHz)** — vectors are rendered directly at target resolution rather than upscaling a low-res raster grid. Note for RetroTINK users: disable `direct_video` (`direct_video=0`, `video_mode=8`) to feed native 1080p rather than upscaling 480p/240p.
  - **Overlays & Persistence**: 65 curated alpha-channel `.art` overlays (846×1080 source PNGs split into translucent/opaque renderer planes with independent `Translucent Blend` and `Opaque Brightness` controls, plus `Open Matte` off-screen inspection). Automatic `.sav` persistence for 4-bank 256 KiB flash (_Vectorblade v1.13_, _Telengard v1.03_), UNI/O & I2C EEPROM homebrew (_Vector Pilot_, _Vector Patrol_, _Thrust_, _Karl Quappe_, _Release_), and high-score preservation for 25 original cartridges.
  - **Known Gaps**: GCE 3D Imager (spinning color/shutter wheel) and GCE Light Pen are not supported in mainline `MiSTer-devel/Vectrex_MiSTer` (lightpen + direct XYZ-over-RGB exist in `Jokippo/Vectrex_MiSTer_XYZ`).
  - **Licensing Boundary**: Top-level MiSTer integration is **GPL-2.0-or-later**; JT49 is **GPL-3.0-or-later**; bundled homebrew ROMs/artwork retain their authors' separate rights (not relicensed under GPL).
- **Vectrex Studio SDK & UVMC2 / PiTrex (Dec 2026)**:
  - **Dual-Core Command-List Architecture**: Core 0 runs game logic and appends packed **24-bit commands** (`12-bit delay | 4-bit VIA reg | 8-bit data`, `3 bytes/cmd`, `21,845` commands in 64 KiB) to a double-buffered SRAM list (`frame n & 1`), publishing via lock-free monotonic counters (`uvm2_frame_request` / `uvm2_frame_done`) with a memory barrier. Core 1 replays commands back-to-back on the 1.5 MHz `~E` bus via **RP2350 PIO + DMA** and samples input strictly during inter-frame `/ZERO`.
  - **Overflow Telemetry**: Explicit `stats.dropped` counter — documentation warns that if `dropped != 0`, visual output is invalid because silent frame truncation masquerades as drawing bugs.
  - **Cross-Platform / WASM Parity**: Layer 2 (`vectrex/vectrexInterface.h`) compiles identically for **RP2350 `.um2`**, **PiTrex `.img`**, **desktop simulator**, and **WASM browser simulator**, with a 9-phase Rust compiler for the VPy language and C/Make targets.
- **Vide IDE (Malban, Jul 2026)**: Remains the canonical 6809 assembly/C + hardware-accurate emulator suite (`Vide.jar` updated Jul 14, 2026), though constrained by Java 1.8 / legacy JOGL issues on macOS Ventura+ (falling back to slower Swing rendering).

_Distinction of Evidence_: Hardware specs, memory map, MiSTer FPGA architecture/modes, and Vectrex Studio's 24-bit command-list/cycle measurements are **verified primary facts** from repository READMEs and SDK docs. Long-term community adoption of `.um2` vs. PiTrex `.img` and future upstreaming of `z00p`'s DE10-Nano ARM PiTrex bridge into mainline `MiSTer-devel` remain **open projections**.

---

## 6. Cross-Platform, Wasm & Android Implications

- **Resolution-Independent Vector Presentation**: Unlike fixed-pixel raster consoles, vector hosts (MiSTer's 125 MHz renderer, WASM WebGPU/Canvas2D, Android Vulkan/GLES) should render display lists **natively at the host's physical DPI/resolution** (e.g., 1080p/4K/mobile retina) rather than rasterizing into a small offscreen bitmap and upscaling.
- **Overlay Compositing Separation**: Separating **vector geometry + dwell brightness** from **translucent/opaque overlay artwork** (`.art` planes) lets a single deterministic cartridge run cleanly across portrait mobile screens, 16:9 desktops, 90° rotated `Tate` cabinets, and `Open Matte` debug views without touching game logic.
- **Strict Producer/Consumer Command Buffer for WASM & Android**: Vectrex Studio's lock-free double-buffered command list (`uvm2_frame_request` / `uvm2_frame_done` + `stats.dropped` overflow counter + inter-frame input snapshot) maps directly to **WebWorker/WASM + main-thread WebGPU** and **Android native render threads**, eliminating mid-frame state tearing and input jitter.

---

## 7. Concrete Relevance to Our Projects (`ROC Arcade`, `id`, `launchpad`, `fleet`, `super`)

1. **ROC Arcade (`doc/roc-arcade-program/`, `#28437`) — Vector Cartridge & Display-List Contract**:
   - Adopt Vectrex Studio's **chained-polyline & explicit drop-counter discipline**: if a ROC Arcade vector/2D host imposes a per-frame command budget (analogous to `30,000` bus cycles / `UVM2_CMD_CAPACITY`), surface any truncation via an explicit `dropped_commands` counter and fail-loud CI gate rather than silently clipping frames.
   - Adopt the **two-layer overlay contract** (translucent tint plane + opaque bezel/HUD plane with independent blend/brightness sliders and `Normal / 90CW / 90CCW` orientation metadata) for retro-inspired ROC Arcade cartridges, keeping pure Roc simulation 100% decoupled from bezel/CRT presentation.
   - Enforce **inter-frame input snapshotting**: sample all player controls once at the frame boundary (analogous to Vectrex's `/ZERO` inter-frame window) so deterministic Roc ticks never observe mid-frame input mutation.
   - Carry **fractional quantization remainder ("debt")** across chained fixed-point vector/path steps (`ramp_params_chain` pattern) to prevent cumulative drift on long polylines.
2. **ROC Arcade & `id` — Multi-Target Host ABI (`libvpy` / `vectrexInterface.h` Pattern)**:
   - Vectrex Studio's 3-tier layering (high-level game API → backend-neutral host contract targeting WASM/desktop/embedded → hardware-specific runtime) mirrors our **Roc pure core → portable host ABI → Web/Android/Linux/RP2350 shell** architecture.
3. **`launchpad` / `fleet` / Nix CI — Calibration & Regression Harness**:
   - Bundle reference calibration modes (like Vectrex's "Buzz" profile and `uvm2_list_count` cycle-budget profiler) into ROC Arcade's headless golden-frame and cycle-budget CI checks so frame-time regressions and off-screen `Open Matte` leaks are caught automatically before deploy.

---

## 8. Primary Citations & References

- [MiSTer-devel/Vectrex_MiSTer — Vectrex (1982) for MiSTer FPGA (Oct–Nov 2026 Overhaul)](https://github.com/MiSTer-devel/Vectrex_MiSTer)
- [Jokippo/Vectrex_MiSTer_XYZ — XYZ-over-RGB & OPL811-OC Lightpen Fork](https://github.com/Jokippo/Vectrex_MiSTer_XYZ)
- [Vectrex Studio SDK — Overview (Dec 2026)](https://www.vectrexstudio.com/sdk/overview)
- [Vectrex Studio SDK — The Hardware (RP2350 UVMC2, /HALT Bus Timing, PSRAM XIP Alias)](https://www.vectrexstudio.com/sdk/hardware)
- [Vectrex Studio SDK — The Command List (24-bit Packed VIA Commands & Overflow Telemetry)](https://www.vectrexstudio.com/sdk/command-list)
- [Vectrex Studio SDK — Drawing (Chained vs. Unchained Stroke Costs & Remainder Debt)](https://www.vectrexstudio.com/sdk/drawing)
- [Vectrex Studio SDK — Input (Inter-Frame /ZERO Reads & Reset Detection)](https://www.vectrexstudio.com/sdk/input)
- [Malban's Vectrex Blog — Vectrex Tutorial II (Canonical Memory Map, Endianness & Wait_Recal)](http://vide.malban.de/help/vectrex-tutorial-ii)
- [Malban's Vectrex Blog — Vide IDE Downloads (Jul 14, 2026 Build)](http://vide.malban.de/download)
- [malbanGit/pitrex-baremetal — Bare-Metal PiTrex Library & Arcade Ports](https://github.com/malbanGit/pitrex-baremetal)
- [Scopetrex — Michael Engel (Hardware Clone & Smith Engineering Royalty-Free History)](https://multicores.org/blog/scopetrex.html)
