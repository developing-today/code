---
slug: arcade-input-to-photon-latency-budget-for-roc-arcade
title: "Targeting <= 1–2 Frame Input-to-Photon Latency in #28437 ROC Arcade Software Hosts"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md
---

# Targeting `<= 1–2` Frame Input-to-Photon Latency in `#28437` ROC Arcade Software Hosts

- **Revision**: `r2` (Deep Research Promotion from `r1`, `2026-12-27`)
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**: [MiSTer FPGA vs. Software Emulation: Arcade Latency & Cycle Accuracy (2026)](mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)

## 1. Executive Summary & Latency Target

At `60 Hz` (`16.67 ms` per frame), arcade action games feel sluggish once end-to-end **input-to-photon** latency exceeds `~33 ms` (`2` frames) and audio feedback feels detached past `~15–20 ms`. Hardware FPGA platforms (`MiSTer`) achieve near-zero buffering by clocking input, logic, and scanout synchronously, whereas general-purpose software hosts accumulate latency across four independent queues: **input polling**, **simulation/frame pacing**, **GPU swapchain/compositor queuing**, and **OS audio mixing**.

To hit a consistent **`<= 1–2` frame (`16.7–33.3 ms`) visual budget** and **`<= 10 ms` glitch-free audio floor** across `#28437` ROC Arcade hosts (Linux Wayland, Windows, macOS, Android, and Web), the host runtime must treat queue depth as a first-class invariant: poll inputs _after_ vblank/frame-wait (just-in-time before simulation), cap `wgpu` swapchain depth via `desired_maximum_frame_latency = 1` (or `2` when GPU work approaches a full refresh), leverage Wayland `wp_fifo_v1` barriers cleanly, and drive Android audio through Oboe/AAudio `LowLatency` double-burst buffers.

## 2. History & Evolution of Software Host Latency Control

- **Swapchain Bloat Era (Triple-Buffering Defaults)**: Traditional desktop drivers and compositors defaulted to `3` frames in flight to hide CPU/GPU bubbles, adding `33–50 ms` of silent queue latency on `60 Hz` displays before a pixel even reached the panel.
- **Explicit Frame-Latency Controls (`wgpu`, DX12, Metal, Wayland `fifo-v1`)**: Modern graphics APIs expose explicit queue bounds—`IDXGISwapChain2::SetMaximumFrameLatency` on DirectX 12, `CAMetalLayer.maximumDrawableCount` on Metal, and `wgpu::SurfaceConfiguration::desired_maximum_frame_latency` in Rust ([wgpu SurfaceConfiguration Docs](https://docs.rs/wgpu/latest/wgpu/type.SurfaceConfiguration.html)). On Linux Wayland, the staging **`fifo-v1`** (`wp_fifo_manager_v1` / `wp_fifo_v1`) protocol (`wayland-protocols 1.45+`) introduces explicit `set_barrier` / `wait_barrier` semantics so Mesa's Vulkan FIFO present mode can enforce strict display-refresh ordering without relying on legacy `wl_surface.frame` callbacks that stall or misfire under nested compositors ([LordOS Wayland Conformance](https://lordos.org/wayland-conformance/), [LordOS WAYLAND.md](https://github.com/lordbasex/LordOS/blob/main/docs/WAYLAND.md)).
- **Low-Latency Mobile Audio (OpenSL ES → AAudio / Oboe)**: Android's Java `AudioTrack` and legacy mixer paths historically added `40–100+ ms` of audio latency. Google's C++ **Oboe** library (wrapping **AAudio** on Android 8.1+ with MMAP/exclusive paths) standardized double-burst buffering (`2 * framesPerBurst`) and dynamic XRun feedback (`getXRunCount()` + `setBufferSizeInFrames()`) to reach sub-`10 ms` output on modern Android devices ([Android Oboe — Low Latency Audio](https://developer.android.com/games/sdk/oboe/low-latency-audio), [Oboe Buffer Terminology](https://github.com/google/oboe/wiki/TechNote_BufferTerminology)).

## 3. Mechanics, Pipelines & Frame-Budget Model

### 3.1 Stage-by-Stage `60 Hz` Latency Budget (`16.67 ms` / frame)

| Pipeline Stage                          | Unoptimized Default                                  | ROC Arcade Target (`60 Hz`)                             | Control Mechanism                                                                            |
| :-------------------------------------- | :--------------------------------------------------- | :------------------------------------------------------ | :------------------------------------------------------------------------------------------- |
| 1. Input Polling & USB/HID              | `4–16 ms` (polled at top of loop before vblank wait) | `1–2 ms` (late-poll immediately after frame-wait)       | Poll HID/gamepad _after_ `get_current_texture()` / vblank release, right before Roc `step()` |
| 2. Roc Simulation (`step()`)            | `1–4 ms`                                             | `<= 2.0 ms` (deterministic fixed `60 Hz` tick)          | Pure Roc state transition; zero heap churn in hot loop                                       |
| 3. GPU Render & Submit                  | `2–8 ms`                                             | `<= 3.0 ms` (2D sprites/tilemaps/CRT shader)            | Single render pass, instanced sprite batching                                                |
| 4. Swapchain / Compositor Queue         | `33–50 ms` (`3` frames in flight)                    | `16.67 ms` (`1` frame) or `<= 33.3 ms` (`2` frames max) | `desired_maximum_frame_latency: 1` (fallback `2`), `PresentMode::Fifo` or `Mailbox`          |
| **Total Input-to-Photon (excl. panel)** | **`40–78 ms` (`2.4–4.7` frames)**                    | **`~18–24 ms` (`1.1–1.5` frames)**                      | Verified with hardware photodiode or high-speed camera (`>= 240 fps`)                        |

### 3.2 `wgpu` Swapchain Depth & Present-Mode Mechanics

Per `wgpu::SurfaceConfiguration` documentation ([wgpu SurfaceConfiguration Docs](https://docs.rs/wgpu/latest/wgpu/type.SurfaceConfiguration.html)):

- **`desired_maximum_frame_latency: 1`**: Minimizes latency above all else by giving a single monitor refresh for all CPU + GPU work to complete. CPU and GPU cannot overlap in parallel, which is an ideal trade-off for 2D/retro ROC Arcade cartridges whose GPU render pass finishes in `< 2 ms`.
- **`desired_maximum_frame_latency: 2`** (the `Surface::get_default_config` default): Allows CPU and GPU to overlap across one refresh each, adding up to `+16.67 ms` on `60 Hz` displays. Use only for heavier 3D/shader cartridges that miss vblank at `1`.
- **Backend Translation & Traps**:
  - **DX12**: Calls `IDXGISwapChain2::SetMaximumFrameLatency(desired_maximum_frame_latency)`. With `PresentMode::Mailbox`, caps FPS to `desired_maximum_frame_latency * Monitor Hz`.
  - **Metal**: Sets `CAMetalLayer.maximumDrawableCount = desired_maximum_frame_latency + 1` (clamped by OS). With `Mailbox`, `2` caps FPS to `2 * Hz` while `>= 3` is uncapped.
  - **Vulkan / Wayland**: `PresentMode::Fifo` is the only mode guaranteed across all adapters; `Mailbox` / `Immediate` / `FifoRelaxed` panic if unsupported unless queried via `SurfaceCapabilities::present_modes` (or using `AutoVsync` / `AutoNoVsync`).
  - **OpenGL**: `desired_maximum_frame_latency` is **ignored**; requires explicit `glFinish()` / fence sync if targeting legacy GL.

### 3.3 Audio Buffer Floor Mechanics

- **Desktop (PipeWire / WASAPI / CoreAudio)**: Target `128–256` frames at `48 kHz` (`2.67–5.33 ms` per period, `5.33–10.67 ms` double-buffered) via exclusive/low-latency callbacks, avoiding blocking mutexes or allocations on the audio callback thread.
- **Android (AAudio / Oboe)**: Request `PerformanceMode::LowLatency` and `SharingMode::Exclusive` (falling back to `Shared`). Oboe automatically sets `BufferSize = 2 * getFramesPerBurst()` (double buffering), whereas raw AAudio defaults much higher ([Android Oboe — Low Latency Audio](https://developer.android.com/games/sdk/oboe/low-latency-audio)). If `getXRunCount()` increments during gameplay, dynamically step `setBufferSizeInFrames()` up by `+1` burst up to `BufferCapacity` rather than hardcoding a bloated static buffer ([Oboe Buffer Terminology](https://github.com/google/oboe/wiki/TechNote_BufferTerminology)).

## 4. Trade-Offs & Failure Modes

1. **Missed Vblank Stutter at `desired_maximum_frame_latency = 1`**: If a single frame's CPU+GPU time spikes past `16.67 ms` (e.g., shader compilation, GC pause, or background OS preemption), `latency = 1` immediately drops to `30 fps` for that refresh (`33.3 ms` frame time). Mitigation: pre-warm all `wgpu` pipelines at cartridge boot and keep Roc simulation allocation-free.
2. **Wayland Nested Compositor Pacing Bugs**: Nested Wayland sessions (such as `gamescope` on Wayland) have documented frame-pacing anomalies where swapchain images release two at a time or exceed FIFO targets when `wp_fifo_v1` barriers interact poorly with compositor vblank prediction ([ValveSoftware/gamescope#2412](https://github.com/ValveSoftware/gamescope/issues/2412)). Always expose a host diagnostic HUD displaying actual inter-vblank delta and allow switching between `Fifo` and `Mailbox` (when supported).
3. **Audio XRun Crackling vs. Latency Creep**: Starting at `1` burst on Android causes audible crackles on heterogeneous SoCs; starting at `2` bursts (`Oboe` default) with automatic XRun backoff balances `<= 10 ms` latency against stability.
4. **Web Browser `requestAnimationFrame` Floor**: Browsers double/triple-buffer compositor output and clamp `requestAnimationFrame` to display refresh with no direct `wp_fifo_v1` or `SetMaximumFrameLatency` control, imposing an unavoidable `2–3` frame floor in WebAssembly builds.

## 5. Cross-Platform, Wasm & Android Implications

| Target Host         | Recommended Present Config                                                | Audio Backend & Target Floor                                                         | Expected End-to-End Budget (`60 Hz`) |
| :------------------ | :------------------------------------------------------------------------ | :----------------------------------------------------------------------------------- | :----------------------------------- |
| **Linux (Wayland)** | `wgpu` Vulkan, `Fifo` + `wp_fifo_v1`, `desired_maximum_frame_latency = 1` | PipeWire / ALSA (`128–256` frames @ `48 kHz`, `5–10 ms`)                             | `~1.1–1.5` frames (`18–25 ms`)       |
| **Windows**         | `wgpu` DX12, `Fifo` (or `Mailbox` on `>= 120 Hz`), `latency = 1`          | WASAPI low-latency / shared IAudioClient3 (`5–10 ms`)                                | `~1.1–1.6` frames (`19–27 ms`)       |
| **macOS**           | `wgpu` Metal, `Fifo`, `latency = 1` (`maximumDrawableCount = 2`)          | CoreAudio (`128–256` frames, `5–10 ms`)                                              | `~1.2–1.7` frames (`20–28 ms`)       |
| **Android**         | `wgpu` Vulkan, `Fifo`, `latency = 1` (fallback `2` on thermal throttle)   | Oboe / AAudio `LowLatency`, `2 * burst` + XRun auto-tune (`6–15 ms`)                 | `~1.5–2.2` frames (`25–36 ms`)       |
| **Web (Wasm)**      | WebGPU/WebGL canvas via `requestAnimationFrame` (browser-managed)         | Web Audio `AudioWorklet` (`latencyHint: "interactive"`, `128`-sample render quantum) | `~2.5–3.5` frames (`42–58 ms`)       |

## 6. Epistemic Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts**:
  - `wgpu::SurfaceConfiguration::desired_maximum_frame_latency` defaults to `2`, maps to `IDXGISwapChain2::SetMaximumFrameLatency` on DX12 and `maximumDrawableCount = N + 1` on Metal, is ignored on OpenGL, and `PresentMode::Fifo` is the sole guaranteed mode ([wgpu SurfaceConfiguration Docs](https://docs.rs/wgpu/latest/wgpu/type.SurfaceConfiguration.html)).
  - Wayland `fifo-v1` (`wp_fifo_manager_v1.get_fifo`, `wp_fifo_v1.set_barrier`, `wp_fifo_v1.wait_barrier`) is a staging Wayland protocol (`wayland-protocols 1.45`) providing FIFO ordering without `wl_surface.frame` callbacks ([LordOS Wayland Conformance](https://lordos.org/wayland-conformance/), [LordOS WAYLAND.md](https://github.com/lordbasex/LordOS/blob/main/docs/WAYLAND.md)).
  - Oboe automatically sets `BufferSize = 2 * getFramesPerBurst()` in low-latency mode and exposes `getXRunCount()` / `setBufferSizeInFrames()` for dynamic glitch mitigation ([Android Oboe — Low Latency Audio](https://developer.android.com/games/sdk/oboe/low-latency-audio), [Oboe Buffer Terminology](https://github.com/google/oboe/wiki/TechNote_BufferTerminology)).
- **Vendor / Author Claims**:
  - Hardware-vs-software comparison writers note that well-tuned software hosts with low swapchain depth approach FPGA feel on `60–120 Hz` displays, though FPGA maintains zero-buffer determinism ([A Certain Kind of Gamer — MiSTer FPGA vs. Software Emulation in 2026](https://acertainkindofgamer.com/2026/10/06/mister-fpga-vs-software-emulation-2026-which-is-closer-to-original/)).
- **Speculation & Unverified Hypotheses**:
  - Exact input-to-photon millisecond numbers for `#28437` ROC Arcade hosts on specific Wayland compositors (Sway, Hyprland, GNOME Mutter, KDE KWin) and Android SoCs remain hardware-dependent projections until measured with a `>= 240 fps` camera or LED-photodiode test rig.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Roc` (`#28437` ROC Arcade)**: Keep cartridge `step(state, input)` strictly deterministic and `< 2 ms` on CPU so the Rust host can safely run `desired_maximum_frame_latency = 1` with late input polling right after `get_current_texture()`. Never let cartridge logic block on audio or file I/O.
- **`Super`**: Standardize a single shared low-latency host harness (`wgpu` `latency = 1` default with CLI/config override to `2`, Oboe/AAudio on Android, PipeWire/WASAPI/CoreAudio on desktop, plus a built-in frame-pacing & XRun telemetry overlay) across all 298 ROC Arcade titles.
- **`id` & `Launchpad`**: Browser-hosted playable demos (`Launchpad` Wasm) will sit at `~2.5–3.5` frames due to browser compositing; surface native desktop/Android downloads from `Launchpad` for tournament/low-latency play, and use `id` for syncing deterministic replay inputs and latency benchmark telemetry.
- **`Fleet`**: Automate headless frame-time regression benchmarks (`step()` p99 `<= 2.0 ms`, zero allocations per tick) in CI; hardware photodiode latency measurements remain a manual/bench-rig verification step.

## 8. Primary Citations

- [`wgpu::SurfaceConfiguration` Documentation — Docs.rs](https://docs.rs/wgpu/latest/wgpu/type.SurfaceConfiguration.html)
- [Low Latency Audio with Oboe — Android Game Development](https://developer.android.com/games/sdk/oboe/low-latency-audio)
- [Oboe TechNote: Buffer Terminology — GitHub (`google/oboe`)](https://github.com/google/oboe/wiki/TechNote_BufferTerminology)
- [Wayland Protocols Support Table (`fifo-v1` / `wp_fifo_v1`)](https://absurdlysuspicious.github.io/wayland-protocols-table/)
- [Wayland & X11 Conformance (`wp_fifo_v1`) — LordOS](https://lordos.org/wayland-conformance/)
- [LordOS `WAYLAND.md` (`wp_fifo_manager_v1` / `fifo-v1`) — GitHub](https://github.com/lordbasex/LordOS/blob/main/docs/WAYLAND.md)
- [Wayland Frame Pacing Issue — `ValveSoftware/gamescope#2412`](https://github.com/ValveSoftware/gamescope/issues/2412)
- [A Certain Kind of Gamer — `MiSTer FPGA` vs. Software Emulation in 2026 (Oct 6, 2026)](https://acertainkindofgamer.com/2026/10/06/mister-fpga-vs-software-emulation-2026-which-is-closer-to-original/)
