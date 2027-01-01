# MiSTer PICO-8 Hybrid FPGA Core (`MiSTer_PICO-8` / `MiSTer_Frontier`) vs. Pure-FPGA `P8 1.0` (2026): ARM HPS + Native `256×224` CRT Video, DDR3/DCFIFO Audio, `.inp` Replay, and CI Manifest Guardrails for `ROC Arcade`

- **Catalog lane**: Games & Engines (`research-library-lane1`)
- **Last verified**: `2026-12-29`
- **Primary projects & milestones covered**:
  - **`MiSTerOrganize/MiSTer_PICO-8`** (`v3.1`–`v3.8+`, Apr–Jun 2026) & **`MiSTer_Frontier`** hybrid core distribution (`2026-05-26` CI infrastructure, `2026-06-08` OSD parity)
  - **`P8 1.0`** pure-FPGA PICO-8 core for MiSTer FPGA (Nov 24, 2026; 100 MHz soft RISC-V + hardware blitter + hardware synth)
  - **`zepto8`** (`samhocevar/zepto8`, WTFPL 2.0) PICO-8 runtime & `z8lua` engine
- **Related catalog entries**:
  - [PICO-8 0.2.6–0.2.7: `z8lua` Preprocessor Removal, Untrusted Cart Security Patch & Splore Prefetch](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
  - [Starter: PICO-8 Splore Cache Prefetching & Untrusted Cartridge Sandboxing for `ROC Arcade`](./starter-pico-8-splore-cache-prefetching-and-untrusted-cartridge-sandboxing-for-roc-arcade-2026.md)
  - [SuperStation One & MiSTer Pi (2026): Cyclone V FPGA Cost Curve & Dual-Output Arcade](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md)
  - [TIC-80 1.4.1 WebGPU Player, Sokol Wasm PCM Channel, and Zig 0.17](./tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026.md)
  - [WASM-4 & Firefly Zero (2025–2026): 64 KB ROMs, `wasmi` Handhelds & Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [`wasmcart` v0.4.7 ABI v4: Sandboxed `.wasc` Cartridges, Deterministic Replay & `romdev` Harness](./wasmcart-v047-abi-v4-sandboxed-wasc-cartridges-gles3-webgpu-deterministic-replay-and-romdev-harness-for-roc-arcade-2026.md)
  - [Zero-Internal-Lag Input Pipeline & Preemptive Frames for `ROC Arcade`](./zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md)

## 1. Executive Summary

Fantasy consoles like **PICO-8** have no historical silicon—their constraints (128×128 display, 16-color palette, 8,192 tokens, software Lua operation budget) exist purely as software rules. Yet in 2026, two distinct MiSTer FPGA implementations demonstrated how to run PICO-8 carts on real 15 kHz analog CRTs with zero scaler latency:

1. **`MiSTerOrganize/MiSTer_PICO-8` (Apr–Jun 2026, Hybrid ARM HPS + FPGA)**: Runs Sam Hocevar's open-source `zepto8` engine (WTFPL 2.0) on the DE10-Nano's 800 MHz dual-core ARM HPS while delegating **video scanout, 48 kHz audio output, and controller input directly to the FPGA fabric**—bypassing the MiSTer scaler for exact NES-timed `256×224 @ 60.10 Hz` analog CRT output. It also ships 4 save-state slots, **8-slot deterministic `.inp` gameplay recording/replay with live takeover**, and battle-tested **`MiSTer_Frontier` CI manifest-hash guardrails**.
2. **`P8 1.0` (Nov 24, 2026, Pure-FPGA Core)**: Executes the entire console inside the FPGA using a **100 MHz soft RISC-V CPU** with custom Lua acceleration instructions, a **hardware blitter**, and a **hardware audio synthesizer**—exposing a fundamental architectural lesson for `ROC Arcade`: software-defined VM budgets (Lua op counts) map poorly onto fixed-clock hardware CPUs compared to host-side native/Wasm execution.

## 2. Hybrid Architecture: `MiSTerOrganize/MiSTer_PICO-8` & `MiSTer_Frontier`

Documented in [`MiSTerOrganize/MiSTer_PICO-8`](https://github.com/MiSTerOrganize/MiSTer_PICO-8) and [`MiSTerOrganize/MiSTer_Frontier`](https://github.com/MiSTerOrganize/MiSTer_Frontier), the hybrid architecture (inspired by the `3SX` MiSTer ARM-to-FPGA video pattern) cleanly separates compute from deterministic hardware I/O:

### 2.1 Video Pipeline (Zero-Lag 15 kHz CRT)

- **ARM HPS side**: `zepto8` executes Lua cart logic and renders `128×128` RGBA frames, converting them to **RGB565** and writing into shared **DDR3** memory.
- **FPGA fabric side**: Reads RGB565 frames directly from DDR3, scales `128×128 → 256×224` using **2× horizontal + 1.75× vertical (Bresenham 4/7)** scaling so pixels render at **8:7 pixel aspect** on CRT TVs, and outputs native analog video bypassing the MiSTer HDMI scaler.
- **Exact NES NTSC timing**: Byte-for-byte identical to the MiSTer NES core's default timing: **5.369 MHz pixel clock** (from the NTSC colorburst crystal), **15,746 Hz** horizontal scan rate, **60.10 Hz** vertical refresh, **47.68 µs** active line time, and **38 lines** of vertical blanking.
- **CRT centering without refresh drift**: OSD `H Position (CRT)` and `V Position (CRT)` (±3 px) shift blanking porches directly on the tube without altering refresh rate; HDMI/scaler users separately use `vscale_border=N` in `MiSTer.ini`.

### 2.2 Audio Pipeline (Dual-Clock DCFIFO & All-Linear Resampling)

- **Hardware path**: `48 kHz` signed 16-bit stereo streamed from ARM to FPGA through a **DDR3 ring buffer** and a **dual-clock DCFIFO** (matching MiSTer's NES/SNES/Genesis audio cores).
- **Resampling fidelity fix**: `src/mister_main.cpp::upsample_mono_to_stereo` was upgraded from sample-and-hold to **linear interpolation** (`22,050 Hz` mono `zepto8` output → `48,000 Hz` stereo FPGA input), matching `zepto8`'s internal `src/pico8/sfx.cpp::get_audio` linear interpolation and eliminating harsh aliasing on percussive transients (e.g., _POOM_ gunshots/explosions).

### 2.3 Save States, Deterministic `.inp` Replays, and Multicart Caveats

- **Save states (4 slots per cart, F1–F4 / OSD)**: Supports hot-swapping `.p8` and `.p8.png` carts mid-game.
  - **Known multicart failure mode**: In PICO-8's multicart model, sub-carts frequently depend on `load("subcart", breadcrumb, params)` from a parent cart and crash if booted standalone. Restoring a save state captured on a different sub-cart therefore requires a two-step load (first press reloads the target cart in default state; second press restores the snapshot).
- **Deterministic `.inp` recording & replay (8 slots per cart)**: Stored under `/media/fat/replays/PICO-8/`. Each `.inp` file is stamped with the **cart identifier and engine version**; cross-cart loads are rejected, engine-version drift logs a warning, and pressing any controller button during playback hands control back to the player live—doubling as a zero-effort bug-reproduction harness.
- **MiSTer-Main limitation**: First-input hitch on the first MGL cart load per session is caused by MiSTer-Main's overlay handler consuming the second button press (unfixable from the core/daemon/RBF layer; subsequent MGL launches in the same session are unaffected).

### 2.4 Real-World Compatibility Bugs Found in `zepto8` (`v3.1`–`v3.8`)

Testing complex PICO-8 carts on `MiSTer_PICO-8` ([GitHub Releases](https://github.com/MiSTerOrganize/MiSTer_PICO-8/releases?ref=readonlymemo.com)) exposed subtle runtime edge cases directly relevant to any fantasy-console or `ROC Arcade` cartridge VM:

- **Extended-memory shorthand masking**: `$`/`%`/`@` peek shorthands in `z8lua/lvm.c` masked addresses with `& 0x7fff` (a pre-PICO-8-0.2.4 vestige), aliasing reads in `0x8000`–`0xFFFF` onto the spritesheet and breaking _Another World_ (`aw.p8`).
- **Pause-menu palette clobber**: Opening the system pause menu issued a bare `pal()` reset every frame, destroying palettes configured once at scene transitions.
- **Secret-palette routing & negative texture wraps**: Fixed `pal(c0, c1, p)` negative `c1` bit-7 routing, negative `mx` modulo wrap in textured lines (_Oblivion Eve_), bulk-POKE print escapes, `s[i]` 1-char substring indexing, and preserving memory pokes across `load()` while resetting Lua globals and `cartdata()`.

### 2.5 `MiSTer_Frontier` Release Engineering & CI Guardrails (`2026-05-26`)

`MiSTer_Frontier` delivers hybrid cores (`pico-8`, `openbor-4086`, `openbor-7533`) via MiSTer's `update_all` (`downloader.ini` + `db.json.zip` + `Master_Daemon` auto-launcher) and introduced two CI guardrails worth adopting verbatim in `ROC Arcade` / `Launchpad`:

1. **Diagnostic-marker gate**: `build.yml` scans `src/` and `bios.p8` for markers (`TEMPORARY PROFILE`, `TEMPORARY DIAG`, `REVERT AFTER MEASURED`). If present, CI compiles the ARM binary as a downloadable workflow artifact for testing but **refuses to commit it to `main`**, keeping `db.json` clean.
2. **30-second manifest auto-rebuild**: Every clean binary commit immediately dispatches `gh workflow run "Build Custom Database"` against `MiSTer_Frontier`, shrinking the `raw.githubusercontent.com` vs. `db.json` hash-mismatch window from up to 24 hours down to ~30 seconds. (Users can also inspect exact hashes/tags beforehand via theypsilon's DB Inspector; note that negative `downloader.ini` filters like `!openbor-4086` strip shared multi-tag infrastructure, so positive filters are recommended.)

## 3. Pure-FPGA Counterpart: `P8 1.0` (November 24, 2026)

Announced on November 24, 2026 ([r/MiSTerFPGA release thread](https://www.reddit.com/r/MiSTerFPGA/comments/1y3rjs2/new_core_p8_10_pico8_carts_on_misterfpga_entirely/)), **`P8 1.0`** takes the opposite design point—implementing PICO-8 **100% inside FPGA fabric** with zero ARM emulation:

- **Hardware architecture**: A **100 MHz soft RISC-V CPU** with custom instructions accelerating Lua execution, paired with a **hardware blitter** for drawing primitives and a **hardware audio synthesizer** fitted to recorded PICO-8 test notes (oscillators, noise, SFX filters/effects; `0x5f40` slowdown and waveform instruments still WIP).
- **Features & constraints**: Supports 2-player joystick/keyboard + mouse, `.p8c` multi-cart bundles, cart saves, and 4 core-version-locked save-state slots; no network/BBS/Splore access.
- **Core performance trade-off**: Because PICO-8 measures its CPU budget in **Lua operations** rather than hardware clock cycles, idioms that are cheap in host C/Lua (metatable lookups, table allocations, builtin calls) are disproportionately expensive on a 100 MHz soft RISC-V core (dropping heavy carts to ~12 fps before targeted optimization to 30 fps), whereas the 800 MHz dual-core ARM HPS in the hybrid core has ample headroom.

## 4. Architecture Comparison for `ROC Arcade (#28437)`

| Dimension                    | `MiSTer_PICO-8` Hybrid (`zepto8` + FPGA)                               | `P8 1.0` Pure FPGA (Soft RISC-V)                         | `ROC Arcade` Host Shell (Desktop / Web / Cabinet)                     |
| ---------------------------- | ---------------------------------------------------------------------- | -------------------------------------------------------- | --------------------------------------------------------------------- |
| **Compute Substrate**        | 800 MHz dual-core ARM HPS (`zepto8` C++ / `z8lua`)                     | 100 MHz soft RISC-V + Lua ISA extensions in FPGA         | Native Roc + Rust/Zig host (or Wasm32 in browser/Android)             |
| **Video & Audio Timing**     | FPGA native `256×224 @ 60.10 Hz` (Bresenham 4/7), DDR3/DCFIFO `48 kHz` | FPGA hardware blitter + hardware synth                   | SDL3/wgpu/sokol fixed-timestep frame pacing + VRR/CRT shader          |
| **Save States & Replay**     | 4 save-state slots + 8 deterministic `.inp` slots with live takeover   | 4 save-state slots (core-version-bound); `.p8c` bundles  | Deterministic state snapshots + version-stamped input logs (`.inp`)   |
| **Budget Fidelity Risk**     | High headroom; edge-case bugs live in `zepto8` API parity              | Software Lua op budget mismatches 100 MHz soft-core cost | Explicit deterministic tick/instruction budgets avoid host-speed skew |
| **Distribution & Integrity** | `MiSTer_Frontier` `db.json` + diagnostic-marker gate + 30s hash sync   | Standalone MiSTer RBF core (no network/BBS)              | Signed immutable cartridge/host manifests (`id` / `Launchpad`)        |

## 5. Concrete Takeaways for `ROC Arcade (#28437)` & `Launchpad`

1. **Adopt version-stamped deterministic `.inp` replay with live takeover**: Mirror `MiSTer_PICO-8`'s `/replays/<core>/` pattern—stamp every `ROC Arcade` input recording with `(cart_hash, runtime_abi_version)`, reject cross-cart playback, warn on runtime drift, and allow instant player takeover on any button press. This serves both attract-mode/leaderboard verification and headless regression testing.
2. **Preserve host-vs-cartridge state boundaries on pause & sub-cart loads**: Never allow a host pause overlay to mutate cartridge palette/draw registers (the `pal()` bug), and explicitly specify whether `ROC Arcade` multi-cart/scene chaining persists linear RAM while resetting script globals—documenting save-state preconditions up front to avoid two-step reload warts.
3. **Port `MiSTer_Frontier`'s two CI manifest guardrails**: Add a **diagnostic-marker CI gate** (blocking accidental profiling/debug flags from publishing to production catalogs) and an **atomic/immediate manifest-hash rebuild trigger** for `ROC Arcade` catalog indexes so clients never hit hash-mismatch failures between binary/cartridge pushes and catalog metadata.
4. **Favor hybrid compute + deterministic scanout over soft-CPU emulation for software-defined fantasy consoles**: When targeting MiSTer Pi / SuperStation One cabinets, running a Roc/Wasm host on ARM HPS with an FPGA scanout/audio bridge delivers far better frame-budget headroom and simpler maintenance than synthesizing a soft CPU for high-level functional/scripting runtimes.

## 6. Sources

1. `MiSTerOrganize/MiSTer_PICO-8` repository & technical README (video/audio architecture, `.inp` replay, save states, CI guardrails): https://github.com/MiSTerOrganize/MiSTer_PICO-8 and https://github.com/MiSTerOrganize/MiSTer_PICO-8/blob/main/README.md
2. `MiSTerOrganize/MiSTer_PICO-8` Releases (`v3.1`–`v3.8`, compatibility fixes, linear audio upsampling, MGL limitation): https://github.com/MiSTerOrganize/MiSTer_PICO-8/releases?ref=readonlymemo.com
3. `MiSTerOrganize/MiSTer_Frontier` hybrid core distribution & `downloader.ini` filter semantics: https://github.com/MiSTerOrganize/MiSTer_Frontier
4. `P8 1.0` pure-FPGA PICO-8 core announcement (soft RISC-V 100 MHz, hardware blitter/synth, Lua budget vs. CPU clock trade-off), Nov 24, 2026: https://www.reddit.com/r/MiSTerFPGA/comments/1y3rjs2/new_core_p8_10_pico8_carts_on_misterfpga_entirely/
5. MiSTer FPGA News (Apr 21, 2026 `MiSTer_PICO-8` launch & Jun 2, 2026 `IGS PGM` core): https://misterfpga.co.uk/news/
6. Sam Hocevar, `zepto8` PICO-8 fantasy console emulator (WTFPL 2.0): https://github.com/samhocevar/zepto8/blob/master/src/pico8/code.cpp
