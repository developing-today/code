# Atari Vector Arcade Hardware (`DVG` & `AVG` — _Asteroids_, _Tempest_, _Battlezone_, _Star Wars_): Display-List Opcodes, `Am2901` Mathbox, `POKEY`/`TMS5220` Audio, `USB-DVG`/MiSTer FPGA, `VecBeamMAME` Analytic Shaders, and ROC Arcade Lessons (2026)

- **Lane**: Research Library Lane 1 — Games & Engines (`research-library-lane1`)
- **Batch**: `research-library-lane1-b176-v1`
- **Status**: Living Research Reference (`2026-12-29`)
- **Program Alignment**: ROC Arcade Catalog (`Refs #28437`, `Refs #20785`)
- **Related Catalog Entries**:
  - [Atari 2600 (`6507` / `TIA`) Racing the Beam, 128-Byte RAM, Stella 7 & Homebrew Lessons](./atari-2600-6507-tia-racing-the-beam-128-byte-ram-stella-7-emulator-and-dasm-batari-basic-homebrew-lessons-for-roc-arcade-2026.md)
  - [Williams / Midway `TMS34010` (`Z`/`Y`/`T`/`Wolf Unit`) Arcade Hardware](./williams-midway-tms34010-z-y-t-wolf-unit-arcade-hardware-architecture-547hz-timing-dma-blitter-dcs-adsp2105-mame-pmask-mister-fpga-and-roc-arcade-lessons-2026.md)
  - [Taito F3 Package System Arcade Hardware](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)
  - [Sega System 16 (`16A`/`16B`) Arcade Hardware & Jotego `JTS16` FPGA](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md)
  - [SuperStation One & MiSTer Pi 2026 Cyclone V FPGA Hardware Cost Curve](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md)
  - [Rive, `dotlottie-rs`, and ThorVG Interactive Vector Runtimes for ROC Arcade & Launchpad](./rive-258-animascript-wasm-renderer-vs-dotlottie-rs-0161-and-thorvg-10-114-interactive-vector-runtimes-for-roc-arcade-and-launchpad-2026.md)

---

## 1. Why Atari Vector Hardware Matters for ROC Arcade

Between 1979 and 1985, Atari built two generations of dedicated display-list coprocessors — the **Digital Vector Generator (`DVG`)** and the **Analog Vector Generator (`AVG`)** — to bypass the prohibitive RAM cost of high-resolution raster framebuffers. Instead of storing a pixel grid, the host CPU writes a compact bytecode program into shared vector RAM, and an independent hardware state machine steers an XY CRT electron beam directly across the phosphor face.

For **ROC Arcade**, Atari's vector architecture is a masterclass in **decoupled deterministic simulation vs. resolution-independent command-buffer rendering**:

1. **Tiny command-buffer bandwidth**: An entire frame of _Asteroids_ or _Tempest_ fits inside a few kilobytes of shared display-list memory — directly analogous to a pure-functional Roc game emitting a flat, arena-allocated draw command stream (`MoveTo`, `LineTo`, `PushScale`, `CallShape`) to a Rust/`wgpu` host.
2. **Hardware instancing via subroutines**: Both `DVG` and `AVG` implement a 4-level subroutine call stack (`JSRL`/`RTSL`) into ROM shape libraries combined with global and local power-of-two scaling, eliminating redundant vertex uploads decades before GPU instancing.
3. **Analytic beam physics vs. raster aliasing**: Modern 2026 vector preservation — notably MAME's persistent `bgfx_vectorcrt` pipeline and `VecBeamMAME` (based on MAME 0.289) — proves that crisp arcade vector aesthetics require **analytic Gaussian line-integral shaders**, HDR phosphor accumulation, intensity-weighted beam width, and subtle blanking/retrace physics rather than naive 1-pixel `LINE_LIST` primitives.

---

## 2. Atari Vector Hardware Lineage (`1979–1985`)

| Generation / System                                     | Representative Titles                                                                        | Host CPU(s)                                         | Vector Coprocessor                                                                        | 3D / Math Coprocessor                                         | Audio Hardware                                                       | Display Monitor                                                     |
| :------------------------------------------------------ | :------------------------------------------------------------------------------------------- | :-------------------------------------------------- | :---------------------------------------------------------------------------------------- | :------------------------------------------------------------ | :------------------------------------------------------------------- | :------------------------------------------------------------------ |
| **Monochrome `DVG`** (1979–1980)                        | _Asteroids_ (1979), _Asteroids Deluxe_ (1980), _Lunar Lander_ (1979)                         | `MOS 6502` (~1.5 MHz)                               | **DVG** (discrete TTL state machine, 10-bit digital X/Y counters + DACs)                  | None                                                          | Discrete analog effects (_Asteroids_); `POKEY` (_Asteroids Deluxe_)  | Electrohome `G05-801`/`G05-802` or Wells-Gardner `19V2000` (B&W XY) |
| **Monochrome `AVG` + Mathbox** (1980)                   | _Battlezone_ (1980), _Red Baron_ (1980)                                                      | `MOS 6502`                                          | **AVG** (analog integrator X/Y deflection)                                                | **Atari Mathbox** (`Am2901` 4-bit-slice ALU array)            | `POKEY` + discrete analog tank/engine audio                          | Electrohome `G05` B&W XY + tinted cellophane overlay                |
| **Color `AVG`** (1980–1982)                             | _Tempest_ (1981), _Space Duel_ (1980), _Gravitar_ (1982), _Black Widow_ (1982)               | `MOS 6502`                                          | **Color AVG** (`1981–1985` state machine + RGB `Z` amps)                                  | Mathbox (`Tempest` only; `X2212` NVRAM)                       | Dual `POKEY` (`2×POKEY` on _Tempest_)                                | Wells-Gardner `19K6100` Color XY ("Quadrascan")                     |
| **Dual-CPU Color `AVG` + Matrix Processor** (1983–1985) | _Star Wars_ (1983), _The Empire Strikes Back_ (1985), _Major Havoc_ (1983), _Quantum_ (1982) | Dual `Motorola MC6809E` @ `1.512 MHz` (_Star Wars_) | **Star Wars–variant Color AVG** (no PCB pincushion correction when paired with Amplifone) | **Matrix Processor** (`Am2901` bit-slice 3D transform engine) | `4×POKEY` @ `1.512 MHz` + `TMS5220` speech @ `640 kHz` (_Star Wars_) | Amplifone Color XY (or Wells-Gardner `19K6100`)                     |

_(Note: Midway's *Omega Race* (1981) also adopted Atari *Asteroids*-style DVG vector hardware paired with a Zilog `Z80` CPU — documented in Norbert Kehrer's [JavaScript Arcade Emulator notes](https://norbertkehrer.github.io/jae.html).)_

---

## 3. Digital Vector Generator (`DVG`) Architecture

As documented in Phil Pemberton's [_Hitch-Hacker's Guide to the Atari Digital Vector Generator_](https://arcarc.xmission.com/PDF_Arcade_Atari_Kee/Hitch-Hacker%E2%80%99s%20Guide%20to%20the%20Atari%20Digital%20Vector%20Generator.pdf), Jed Margolin's _The Secret Lives of Vector Generators_, [Computer Archeology's DVG reference](https://www.computerarcheology.com/Arcade/Asteroids/DVG.html), and Nick Mikstas's [gate-level `Asteroids HDL` reconstruction](https://nmikstas.github.io/portfolio/asteroidsHDL/asteroidsHDL.html), the `DVG` is a custom TTL CPU built from ~20 distinct small-scale IC types:

- **Program Counter & Stack**: 12-bit program counter addressing an 8 KB shared vector memory space (`4 KB` Vector RAM for dynamic frame lists + `4 KB` Vector ROM for reusable shape subroutines such as asteroids, ships, UFOs, and alphanumeric glyphs), backed by a **4-level hardware return stack** and an 8-micro-instruction PROM state machine.
- **Word Fetching**: The `6502` writes bytes into shared RAM; the `DVG` fetches 16-bit little-endian words (`LSB` first) starting when the `6502` asserts `DMAGO`, holding idle in state `0` when `HALT` is set.
- **Coordinate Space**: 10-bit unsigned screen coordinates from `(0, 0)` (bottom-left) to `(1023, 1023)` (top-right). Relative vector deltas use **sign-magnitude** encoding (high bit = negative, creating two zero representations), while absolute cursor loads (`LABS`) use two's complement.
- **Intensity (`Z[3:0]`)**: 4-bit brightness (`0` = beam blanked / move without drawing; `15` = peak brightness).

### 3.1 `DVG` Instruction Set & Dual-Layer Power-of-Two Scaling

| Opcode (High Nibble) | Mnemonic       | Size              | Operation                                                                                                                                                                                                                                   |
| :------------------- | :------------- | :---------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `0x0`–`0x9`          | `VCTR` (`VEC`) | 2 words (4 bytes) | Draw relative vector `(±ΔX, ±ΔY)` with 4-bit intensity `Z` and local power-of-two scale (`0x9` = `÷1`, `0x8` = `÷2`, ..., `0x0` = `÷512`).                                                                                                  |
| `0xA`                | `LABS` (`CUR`) | 2 words (4 bytes) | Load absolute `(X[9:0], Y[9:0])` beam cursor and set the 4-bit **global scale factor** (`SF[3:0]`) applied to subsequent vectors.                                                                                                           |
| `0xB`                | `HALT`         | 1 word (2 bytes)  | Stop state machine, set `HALT` flip-flop, wait for next `DMAGO` from `6502`.                                                                                                                                                                |
| `0xC`                | `JSRL`         | 1 word (2 bytes)  | Push return address onto 4-level stack and jump to 12-bit subroutine address in Vector ROM/RAM.                                                                                                                                             |
| `0xD`                | `RTSL`         | 1 word (2 bytes)  | Pop return address from stack and resume caller.                                                                                                                                                                                            |
| `0xE`                | `JMPL`         | 1 word (2 bytes)  | Unconditional jump to 12-bit address (no stack push).                                                                                                                                                                                       |
| `0xF`                | `SVEC`         | 1 word (2 bytes)  | **Short Vector**: compact single-word vector with 2-bit `X`/`Y` deltas, sign bits, 4-bit `Z`, and 2-bit scale (`÷128`, `÷64`, `÷32`, `÷16`) — heavily used for fast alphanumeric glyph subroutines (e.g., drawing `'A'` in 7 `SVEC` words). |

**Why dual-layer scaling is clever**: The `DVG` combines the 4-bit global scale (`LABS`) and the 4-bit local scale (`VCTR`/`SVEC`) by 4-bit addition (ignoring carry) to index the vector timer divisor. That allows _Asteroids_ to store a single canonical rock outline in Vector ROM and instantiate large, medium, and small asteroids simply by changing the global scale before `JSRL`.

---

## 4. Analog Vector Generator (`AVG`), `Am2901` Mathbox, and _Star Wars_ Matrix Processor

### 4.1 Why Atari Moved from `DVG` to `AVG`

Digital counters in the `DVG` stepped the X/Y DACs discretely, causing visible stair-stepping on angled lines and limiting throughput for dense 3D scenes. Starting with _Battlezone_ (1980) and color titles like _Tempest_ (1981), Atari replaced digital position counters with **analog op-amp integrators** (`AVG`, documented in [`avg.txt`](https://www.arcarc.xmission.com/Tech/Asteroid%20Tech/avg.txt)):

- **Smooth continuous strokes**: Instead of stepping discrete coordinates, the `AVG` feeds proportional X/Y slope currents into analog integrators for a timed duration, drawing razor-sharp continuous lines at any angle.
- **Odd-then-even byte addressing**: On _Tempest_-class `AVG` boards, the state machine fetches instruction bytes in odd-to-even order (`4001, 4000, 4003, 4002...`), encoding 3-bit opcodes (`OOO`), 3-bit relative intensity (`ZZZ`), and one's-complement negative deltas (`SDRAW` opcode `010`, `JSR` into ROM alphanumeric lookup tables, color/stat commands, and center-beam `CNTR` commands to prevent analog integrator drift).
- **Drift calibration (`CNTR`)**: Because analog integrators accumulate DC offset error over long draw chains, `AVG` display lists periodically execute a `CNTR` (center) instruction to discharge the integrator capacitors back to `(0, 0)` before starting the next object cluster.

### 4.2 `Am2901` Bit-Slice 3D Math Acceleration (_Battlezone_, _Tempest_, _Star Wars_)

An 8-bit `6502` or `MC6809E` at ~1.5 MHz could not compute real-time 3D rotation matrices and perspective divides at arcade frame rates. Atari solved this with custom microcoded coprocessors built from **AMD `Am2901` 4-bit-slice ALU chips**:

- **Atari Mathbox (_Battlezone_, _Red Baron_, _Tempest_)**: Memory-mapped microcoded arithmetic engine (documented in [6502 Disassembly's Battlezone Mathbox notes](https://6502disassembly.com/va-battlezone/mathbox.html) following the October 2021 _Battlezone_ source release) performing signed 16-bit multiplies, divides, and 2D/3D coordinate rotations asynchronously while the `6502` runs game logic.
- **Atari _Star Wars_ Matrix Processor (`1983`)**: Pair of `Motorola MC6809E` CPUs @ `1.512 MHz` (one main game CPU, one dedicated sound CPU driving **`4×POKEY` @ `1.512 MHz`** plus a **`TMS5220` LPC speech synthesizer @ `640 kHz`**; see [PixelatedArcade _Star Wars_ Tech Specs](https://pixelatedarcade.com/games/star-wars/techspecs) and [`phosphor-emulator`](https://github.com/patsoffice/phosphor-emulator)) paired with an `Am2901`-based **Matrix Processor** that executes 3D matrix transforms and perspective projection directly into the color `AVG` display list.

---

## 5. XY Vector CRT Physics, Failure Modes & Easter Eggs

As detailed in the [Wells-Gardner `19K6100` Vector Monitor FAQ](https://arcarc.xmission.com/PDF_Monitors/FAQ%20Wells%20Gardner%206100%20Version%201.1%20dated%2013%20June%202022.pdf) and the [Black & White Vector Monitor FAQ](https://arcarc.xmission.com/PDF_Monitors/FAQ%20Black%20and%20White%20XY%20Version%201.1%20dated%207%20Feb%2002.pdf):

- **Audio-amplifier deflection**: Unlike raster CRTs (which sweep fixed sawtooth frequencies through resonant flyback circuits), XY monitors drive the X and Y deflection coils with **linear class-AB push-pull amplifiers** (chassis-mounted `2N3716`/`2N3792` output transistors at `±30 V DC`), structurally identical to high-power audio amplifiers.
- **Spot Killer protection**: If the game PCB crashes or deflection drive fails, an unmoving electron beam will burn a permanent hole in the CRT center phosphor within seconds. Both `G05` and `19K6100` monitors include a **spot killer circuit** that detects missing deflection activity and blanks the `Z` gun amplifier (illuminating a diagnostic LED on the deflection board).
- **Pincushioning & Amplifone differences**: `Wells-Gardner 19K6100` monitors rely on pincushion correction on the game PCB, whereas boards built for the **Amplifone** color XY monitor (_Star Wars_, _Major Havoc_, _Quantum_) omit PCB pincushion correction because the Amplifone chassis handles geometry correction internally.
- **Blanking-trace Easter eggs**: Turning up monitor brightness slightly prevents the `Z` amp from fully shutting off during intensity-`0` beam moves, revealing the hidden flight path of the beam. _Star Wars_ programmers deliberately ordered starfield and Death Star explosion dots so these faint retrace lines spell `"MAY THE FORCE BE WITH YOU"` on odd waves `1–31` and `"HALLY MARGOLIN RIVERA AVELLAR VICKERS DURFEY"` (the dev team's surnames).

---

## 6. 2026 Preservation Ecosystem: `USB-DVG`, MiSTer FPGA, and `VecBeamMAME`

### 6.1 Hardware FPGA & Real XY CRT Bridges (`MiSTer FPGA` + `USB-DVG`)

- **MiSTer FPGA vector cores**: The [MiSTer FPGA Arcade core library](https://mister-devel.github.io/MkDocs_MiSTer/cores/arcade/) preserves cycle-accurate gate-level recreations of _Asteroids_, _Tempest_, _Black Widow_, and _Vectrex_, outputting crisp scaled video over HDMI.
- **`USB-DVG` real-CRT bridge (2026)**: As demonstrated in late-2026 cabinet builds ([Macros Arcade, Sep 2026](https://macros-arcade.com/2026/09/22/usb-dvg-and-mister-fitted-to-cabinets/)), pairing a **MiSTer FPGA** or MAME host with a **`USB-DVG`** DAC interface allows modern preservation hardware to drive authentic Wells-Gardner / Electrohome XY CRT monitors directly with real analog X/Y/RGB voltages — avoiding raster quantization entirely.

### 6.2 Software Emulation & Analytic Vector Shaders (`MAME BGFX` & `VecBeamMAME`, 2026)

Historically, rasterizing vector lines on LCD/OLED panels looked sterile or overly thick because classic OpenGL/D3D line quads failed to model CRT beam energy. Two 2026-era developments solve this:

1. **Stock MAME Persistent Vector CRT (`bgfx_vectorcrt`)**: Documented in [MAME's BGFX documentation](https://docs.mamedev.org/advanced/bgfx.html), enabling `bgfx_vectorcrt` activates a persistent BGFX vector CRT renderer using **HDR phosphor accumulation, Gaussian beam rendering, scan-order variation, and multi-pass bloom** (alongside classic HLSL `beam_width_min`, `beam_width_max`, and `beam_intensity_weight` in [MAME HLSL docs](https://docs.mamedev.org/advanced/hlsl.html)).
2. **`VecBeamMAME` (based on MAME `0.289`)**: As documented in [`VecBeamMAME/docs/vecbeammame/startup-options.md`](https://github.com/okaz-code/VecBeamMAME/blob/main/docs/vecbeammame/startup-options.md), `VecBeamMAME` advances software vector rendering with:
   - **Analytic Gaussian line integrals (`vector_engine=analytic`)**: Evaluates each line segment's Gaussian energy integral analytically in the fragment shader so sub-pixel lines stay continuous and vertex joins never double-brighten or gap (replacing classic quad + endpoint-fan geometry).
   - **Resolution-independent width normalization (`bgfx_render_scale` / `bgfx_output_scale`)**: Decouples internal glow/beam resolution from window resolution without changing perceived line thickness.
   - **High-refresh & HDR beam physics**: Supports `120 Hz` presentation (`-vector_present_rate 120`), HDR peak-luminance tone rolloff (`bgfx_hdr` via DXGI / macOS EDR), optional blanking-retrace leakage (`vector_blank_leak`, reproducing the faint _Star Wars_ retrace paths), and opt-in `vector_window_scatter` for analog hold jitter.

---

## 7. Actionable Lessons & Architecture Patterns for ROC Arcade (`#28437`)

| Atari Vector Principle                                   | Direct Application to ROC Arcade (Roc + Rust/`wgpu` Host)                                                                                                                                                                 | Concrete Implementation Target                                                                                                                                                                                                                                             |
| :------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Shared-RAM Display List (`DVG`/`AVG`)**                | Keep the Roc game pure and deterministic: each fixed-timestep tick returns a compact, flat `List VectorCmd` (`MoveTo`, `LineTo`, `PushScale`, `CallGlyph`, `SetColorIntensity`) instead of mutating GPU buffers directly. | Add a `VectorDisplayList` ABI slice to the ROC Arcade host renderer contract so vector-style games (_Asteroids_-, _Tempest_-, and _Battlezone_-inspired titles) serialize at `< 8 KB/frame` — ideal for deterministic rollback netcode and replay files.                   |
| **ROM Shape Subroutines + Dual Scaling (`JSRL`/`LABS`)** | Pre-register immutable vector shape tables (glyphs, ships, enemies, HUD icons) at boot; per-frame Roc commands emit only `(shape_id, transform_2d, intensity)` instances.                                                 | Cuts per-frame FFI boundary marshaling between Roc and Rust by >80% for wireframe/vector games.                                                                                                                                                                            |
| **Analytic Gaussian Line Integral (`VecBeamMAME`)**      | Do **not** render ROC Arcade vector games with raw `wgpu::PrimitiveTopology::LineList` (which is locked to 1 px on Vulkan/Metal/WebGPU and aliases badly).                                                                | Implement a dedicated `wgpu` instanced-quad **analytic Gaussian beam shader** with HDR additive accumulation, intensity-weighted bloom, and exponential phosphor decay buffer (configurable `phosphor_decay`, `beam_sigma`, `bloom_overdrive`, and optional `blank_leak`). |
| **Analog `CNTR` / Beam Budget Discipline**               | Real `AVG` games had a finite per-frame beam-time budget before flicker set in, enforcing clean, readable visual hierarchy.                                                                                               | Expose a deterministic **vector segment / ink budget meter** in ROC Arcade's debug overlay so vector titles keep crisp readability at `60`/`120 Hz` on both desktop and mobile/Android screens.                                                                            |
| **Dual-Output Hardware Target**                          | Keep the logical coordinate space normalized (`0..1023` or `[-1.0, 1.0]` fixed-point) independent of display pixel density.                                                                                               | Enables crisp rendering on 4K OLEDs, mobile displays, and even future `USB-DVG` / oscilloscope XY DAC export modes from the exact same Roc display list.                                                                                                                   |

---

## 8. Queued Follow-Up Research Topics (Lane 1 Backlog)

1. **DECO Cassette System (`1980`) & 2026 MiSTer FPGA Core (`DECOCassette`, Jun 2026)**: Data East's encrypted cassette-tape arcade platform, security dongles, and June 2026 FPGA preservation lessons (flagged from [RetroFPGA MiSTer Core Releases](https://retrofpga.com/)).
2. **Sega System 32 & Super Scaler Sprite-Scaling Architecture (`Arcade-SegaSystem32`, Aug 2026)**: V60 32-bit CPU, dual-monitor support, hardware sprite scaling/rotation, and August 2026 MiSTer FPGA preservation lessons (flagged from [RetroFPGA](https://retrofpga.com/)).
3. **Cinematronics Digital Vector CPU (_Space Wars_, _Star Castle_, _Tail Gunner_)**: Contrast Atari's memory-mapped `DVG`/`AVG` coprocessors against Larry Rosenthal's custom 12-bit discrete TTL CPU (`CCPU`) that drove digital XY monitors directly without a separate game processor.

---

## 9. Primary Sources & References

- Phil Pemberton, [_Hitch-Hacker's Guide to the Atari Digital Vector Generator_](https://arcarc.xmission.com/PDF_Arcade_Atari_Kee/Hitch-Hacker%E2%80%99s%20Guide%20to%20the%20Atari%20Digital%20Vector%20Generator.pdf)
- Computer Archeology, [_DVG — Asteroids Digital Vector Generator_](https://www.computerarcheology.com/Arcade/Asteroids/DVG.html)
- Nick Mikstas, [_Asteroids HDL (Gate-Level DVG Reconstruction)_](https://nmikstas.github.io/portfolio/asteroidsHDL/asteroidsHDL.html)
- Atari Color Vector Generator Theory of Operation (`1981–1985`), [`avg.txt`](https://www.arcarc.xmission.com/Tech/Asteroid%20Tech/avg.txt)
- 6502 Disassembly Projects, [_Atari Math Box (Battlezone)_](https://6502disassembly.com/va-battlezone/mathbox.html)
- PixelatedArcade, [_Star Wars Technical Specs_](https://pixelatedarcade.com/games/star-wars/techspecs)
- Norbert Kehrer, [_JavaScript Arcade Emulator (Atari DVG/AVG & Omega Race lineage)_](https://norbertkehrer.github.io/jae.html)
- `phosphor-emulator`, [_Tempest & Star Wars Hardware Notes_](https://github.com/patsoffice/phosphor-emulator)
- Wells-Gardner, [_19K6100 Color Vector Monitor FAQ and Guide (v1.1)_](https://arcarc.xmission.com/PDF_Monitors/FAQ%20Wells%20Gardner%206100%20Version%201.1%20dated%2013%20June%202022.pdf)
- [_Black & White Vector Monitor FAQ and Guide (G05-801/802, 19V2000)_](https://arcarc.xmission.com/PDF_Monitors/FAQ%20Black%20and%20White%20XY%20Version%201.1%20dated%207%20Feb%2002.pdf)
- MAME Documentation, [_BGFX Effects (`bgfx_vectorcrt`)_](https://docs.mamedev.org/advanced/bgfx.html) and [_HLSL Effects for Windows_](https://docs.mamedev.org/advanced/hlsl.html)
- `VecBeamMAME` (based on MAME 0.289), [_Startup Options & Analytic Gaussian Vector Engine_](https://github.com/okaz-code/VecBeamMAME/blob/main/docs/vecbeammame/startup-options.md)
- Macros Arcade (Sep 22, 2026), [_USB-DVG and MiSTer Fitted to Cabinets_](https://macros-arcade.com/2026/09/22/usb-dvg-and-mister-fitted-to-cabinets/)
- MiSTer FPGA Documentation, [_Arcade Cores_](https://mister-devel.github.io/MkDocs_MiSTer/cores/arcade/) and [RetroFPGA Core Releases](https://retrofpga.com/)
