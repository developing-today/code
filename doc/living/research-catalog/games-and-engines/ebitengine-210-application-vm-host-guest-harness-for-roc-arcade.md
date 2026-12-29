# Ebitengine v2.10 Application VM Host-Guest Harness Pattern for ROC Arcade

- **Slug**: `ebitengine-210-application-vm-host-guest-harness-for-roc-arcade`
- **Category**: Headless Game Testing, Host-Guest Architecture & Shader Precompilation
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b052`
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Items**:
  - [Ebitengine v2.10.0 (Sept 2026 Refresh): Pure Go Desktop (Zero Cgo), Application Virtualization (VM) & Shader Precompilation](./ebitengine-210-pure-go-desktop-application-vm-and-shader-precomp-2026.md)
  - [Raylib 6.0 `PLATFORM_MEMORY` Headless Golden-Frame Testing](./raylib-60-platform-memory-headless-golden-frame-testing.md)
  - [ROC Arcade Fixed-Point Determinism & Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)
  - [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

## 1. Executive Summary

Released **September 8, 2026** (requiring Go `1.25+`), **Ebitengine `v2.10.0`** introduced **Application Virtualization (VM)** alongside **100% pure-Go desktop builds** and experimental **`exp/shaderprecomp`** ([Ebitengine v2.10.0 Blog](https://ebitengine.org/en/blog/v2.10.0.html), [Ebitengine 2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html)). Its host-guest VM architecture maps directly onto **ROC Arcade (`#28437`)** cartridge testing and AI-agent playtesting:

1. **Process-Isolated Host-Guest Protocol**: An Ebitengine game runs as a **guest in a separate process** controlled by a **host** that injects synthetic input, drives `Update()`/`Draw()` tick pacing, receives draw commands to execute on its own graphics backend, and captures **per-player audio streams**—requiring explicit author opt-in (`ebitenginevmguest` build tag or `ebiten.RunGameOptions.VMGuestEndpoint`) to prevent unauthorized external automation.
2. **Deterministic Headless CI & AI-Agent Playtesting**: Ebitengine ships an official `run-ebitengine-app-headless` agent skill so automated test suites and coding agents can step games, capture framebuffers/audio, and debug behavior without a display server or Xvfb.
3. **Build-Time Shader Precompilation (`exp/shaderprecomp`)**: Collecting shaders via `shadercollector` keyed by `SourceID` cuts runtime shader compilation stutter—providing a clean model for precompiling ROC Arcade's WGSL CRT/scanline pipelines at build time.

## 2. History & Evolution

Historically, automated testing of 2D arcade games required fragile Xvfb/headless-EGL setups, screen-scraping OS windows, or mocking out the entire renderer. Across 2025–2026, Ebitengine completed two multi-year architectural shifts that converged in `v2.10.0` (with patch releases through `v2.10.7`) ([Ebitengine 2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html)):

- **Zero-Cgo Desktop (`purego`)**: Eliminated C compilers and platform SDK headers across Windows, macOS, Linux, and BSD, simplifying single-toolchain cross-compilation.
- **Host-Controlled Virtualization**: Decoupled game logic from windowing and audio devices by turning the engine boundary into an explicit IPC command stream—mirroring how ROC Arcade separates pure Roc game cartridges from native/Wasm Rust hosts.

## 3. Architecture, Mechanics & State Models

### 3.1 Ebitengine v2.10 VM vs. ROC Arcade Headless Host-Guest Contract

| Dimension                | Ebitengine v2.10 Application VM                                                           | ROC Arcade Headless Harness Specification                                                                                            |
| ------------------------ | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| **Boundary & Isolation** | Guest runs in a separate OS process; host connects via `VMGuestEndpoint`                  | Pure Roc cartridge compiled to native `.so`/staticlib or `wasm32` stepped by Rust host CLI                                           |
| **Opt-In Security Gate** | Disabled by default; requires `ebitenginevmguest` build tag or explicit `VMGuestEndpoint` | Release arcade builds disable external control sockets; headless harness uses explicit `--headless-harness` host binary              |
| **Tick & Input Control** | Host injects input and explicitly drives guest `Update()` and `Draw()` cadence            | Host feeds deterministic `InputFrame { tick: u64, buttons: u16, axes: [i16; 2] }` JSONL/binary stream and calls `step()`             |
| **Graphics Capture**     | Guest streams drawing commands to host; host executes on its graphics backend             | Cartridge emits pure `DrawCmd` list; headless host rasterizes via software/Vello-CPU backend to RGBA8 PNG + BLAKE3 hash              |
| **Audio Capture**        | Host receives audio as a separate stream per player                                       | Fixed sample-per-tick framing: **48,000 Hz / 60 Hz = 800 stereo i16 frames/tick** (`3,200` bytes/tick), hashed alongside framebuffer |

### 3.2 Audio Buffer Determinism Contract

Real-time OS audio callbacks (CoreAudio, ALSA/PipeWire, WASAPI, AAudio) pull variable buffer sizes (`128`–`512` frames) on asynchronous hardware clocks, which destroys headless determinism. Following Ebitengine's host-captured audio stream model, ROC Arcade's headless runner should enforce **tick-synchronous PCM pulling**:

- **Fixed Ratio**: At `60 Hz` simulation ticks and `48,000 Hz` sample rate, every `step(tick)` produces **exact `800` stereo `i16` frames** (or `400` frames at `120 Hz`, `960` frames at `50 Hz` PAL).
- **Combined Golden Hash**: Hash `BLAKE3(tick || framebuffer_rgba8 || audio_pcm_i16_le)` every `N` ticks (e.g., every 60 ticks + final tick) so regressions in either rendering or synth/SFX audio fail CI deterministically.

### 3.3 Minimal Agent Playtest Protocol (JSONL / CLI)

Mirroring Ebitengine's `run-ebitengine-app-headless` agent workflow, a ROC Arcade headless CLI (`roc-arcade-headless`) should expose a stateless, scriptable stdio/JSONL loop requiring zero GPU or Xvfb:

```json
{"cmd":"reset","seed":42,"cartridge":"pong"}
{"cmd":"step","ticks":30,"input":{"p1_up":true}}
{"cmd":"capture","png":"frame_0030.png","pcm":"audio_0030.pcm","hash":true}
```

### 3.4 Shader Precompilation (`exp/shaderprecomp` → WGSL)

Ebitengine's `shadercollector` scans packages and dependencies, compiles Kage shaders ahead of time, and keys them by a `SourceID`—explicitly warning that `SourceID` can change across engine versions, requiring re-collection on upgrade ([Ebitengine 2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html)). For ROC Arcade's WGSL CRT/scanline/bloom shaders:

- Validate and pre-parse WGSL via `naga` at build time (catching syntax/binding errors in CI rather than at player launch), emit version-keyed SPIR-V/MSL/DXIL/WGSL bundles tagged with `(wgpu_version, naga_version, wgsl_blake3)`, and fall back to runtime compilation if cache keys mismatch.

## 4. Trade-Offs & Failure Modes

- **IPC Serialization Overhead**: Streaming per-frame draw commands and audio across a process boundary adds serialization cost vs. in-process library embedding; fine for CI/agent playtesting and embedded tools, but latency-sensitive 120 Hz local play should keep the host and cartridge in-process.
- **GPU vs. Software Rasterizer Hash Divergence**: Hardware GPU drivers (Vulkan/Metal/DX12) differ in subpixel rounding and MSAA coverage across vendors. Golden framebuffer hashes in CI must run on a pinned CPU software rasterizer (or compare via perceptual SSIM/PSNR threshold on GPU runners) while keeping simulation-state and PCM audio hashes bit-exact.
- **Shader Cache Invalidation Drift**: Just as Ebitengine's `SourceID` changes between versions, precompiled `wgpu` pipeline caches or translated shaders can break silently across driver/backend upgrades unless keyed by backend ABI version.
- **Security of Always-On Automation Hooks**: Leaving an unauthenticated VM control socket compiled into shipping binaries enables trivial cheating or unauthorized automation; Ebitengine's explicit compile-time opt-in (`ebitenginevmguest`) is a pattern ROC Arcade should strictly preserve.

## 5. Cross-Platform, Wasm & Android Implications

- **Linux / macOS / Windows CI**: Pure-CPU headless stepping runs identically on Linux ARM64/x86-64 CI runners without Xvfb, Mesa, or GPU passthrough.
- **WebAssembly (`wasm32`)**: A pure Roc cartridge compiled to Wasm can run under the exact same JSONL host-guest harness in Node/Wasmtime for CI, then mount onto a WebGPU/Canvas2D + AudioWorklet host in browsers.
- **Android**: Pre-validated WGSL/SPIR-V shaders cut first-frame pipeline compilation stutter on mobile Adreno/Mali GPUs, and Ebitengine `v2.10`'s `exp/textinput` Android/iOS IME callback model (`textinput.Composer`) is a useful reference for high-score name entry and search overlays on mobile arcade shells.

## 6. Evidence Classification

### Verified Facts

- Ebitengine `v2.10.0` (released Sep 8, 2026; Go `1.25+`) ships Application Virtualization (guest in a separate process controlled by a host with input injection, draw-command forwarding, and per-player audio capture), explicit opt-in via `ebitenginevmguest` build tag or `ebiten.RunGameOptions.VMGuestEndpoint`, pure-Go desktop builds with zero Cgo, `run-ebitengine-app-headless` AI-agent skill, and experimental `exp/shaderprecomp` (`shadercollector` + version-sensitive `SourceID`) ([Ebitengine v2.10.0 Blog](https://ebitengine.org/en/blog/v2.10.0.html), [Ebitengine 2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html)).

### Vendor / Author Claims

- Ebitengine authors state that `exp/shaderprecomp` reduces runtime shader compilation work and shortens loading times, and that `run-ebitengine-app-headless` lets AI agents automatically debug Ebitengine applications.

### Speculation & Open Questions

- Whether ROC Arcade's 298-game catalog should standardize on exact software-rasterized PNG hashes vs. `DrawCmd`-stream BLAKE3 hashes for fast PR gates (with software PNG diffs on nightly runs) should be benchmarked once the first 10 cartridges implement the headless harness.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Roc` Arcade (`#28437`)**: Adopt Ebitengine's opt-in host-guest split directly: keep cartridges pure (`step(input) -> (state, draw_cmds, pcm_800)`), ship a dedicated `roc-arcade-headless` JSONL runner for CI golden tests and AI-agent playtesting, and pre-validate WGSL CRT shaders with `naga` at build time.
- **`Launchpad` & `id`**: Embed arcade cartridges inside `Launchpad` workspace panes using the same host-guest command boundary, letting `id` capture deterministic PNG + PCM repro bundles whenever a user or agent files a bug.
- **`Super` & `Fleet`**: Run headless cartridge regression suites across all 298 games on CPU-only `Fleet` Linux runners with zero GPU/Xvfb dependencies.

## 8. Primary Citations

1. Hajime Hoshi, _Ebitengine v2.10.0 Released_, ebitengine.org (Sep 8, 2026): https://ebitengine.org/en/blog/v2.10.0.html
2. Ebitengine Project, _Ebitengine 2.10 Release Notes (v2.10.0–v2.10.7: Application Virtualization, `exp/shaderprecomp`, Pure Go Desktop)_, ebitengine.org (2026): https://ebitengine.org/en/documents/2.10.html
