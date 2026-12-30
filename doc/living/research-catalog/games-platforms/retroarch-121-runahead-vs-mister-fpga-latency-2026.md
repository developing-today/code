---
slug: retroarch-121-runahead-vs-mister-fpga-latency-2026
title: "Retro Emulation Latency Engineering: RetroArch 1.21 Run-Ahead & Preemptive Frames vs. MiSTer FPGA"
category: games-platforms
lane: games-and-engines
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - ../crosscutting/latency-ladder.md
  - ../software-tools/love2d-12-sdl3-vulkan-metal-opengl.md
---

# Retro Emulation Latency Engineering: RetroArch `1.21` Run-Ahead & Preemptive Frames vs. MiSTer FPGA

## Summary

Achieving original-CRT feel in modern arcade and retro hosts requires measuring the **entire** input-to-photon-and-ear chain, not just visual frame time. While **RetroArch `1.21`** (Apr 2025) achieves `<= 16ms` (next-frame) visual response via **Vulkan/DRM-KMS low swapchains, GPU Hard Sync, Frame Delay, and Run-Ahead / Preemptive Frames**, real-world 2025–2026 testing against **MiSTer FPGA** highlights three hard engineering limits: variable-delay rollback artifacts ("1 frame of lies"), 3D core texture corruption (`beetle-psx-libretro#977`), and software audio buffer latency (~32ms / 2 frames).

## Architecture & Evolution

- **RetroArch's Software Latency Stack (`1.21.0`, Apr 29, 2025)**:
  - **Display & Sync**: Vulkan and Linux **DRM/KMS** (bootable without X11) allow tightening swapchain depth (`2`–`4`), disabling threaded video, enabling GPU Hard Sync, and using **Frame Delay** to poll controller inputs as late as possible before scanout.
  - **Run-Ahead & Preemptive Frames**: Speculatively fast-forwards emulation using save-state rollbacks to cancel out a game's own internal 1–2 frame input pipeline—achieving next-frame (`0`–`16ms`, ~8ms average at 60 Hz) visual response on compatible 2D cores.
- **MiSTer FPGA Baseline**:
  - Reproduces original console hardware timing cycle-simultaneously in FPGA logic with sub-millisecond audio and video output (including analog CRT RGB), requiring zero save-state rollback hacks.

## Design Trade-Offs & Failure Modes

- **Variable Internal Game Delay ("1 Frame of Lies")**: Many classic games have _mixed_ internal latencies across actions (e.g., Super Mario World takes 2 frames for most movement but only 1 frame to release a held shell). Setting 2 frames of Run-Ahead causes jarring single-frame visual rollbacks or impossible action flips during rapid directional/puzzle inputs.
- **3D Core Corruption Under Rollback**: Save-state rollback on complex 3D GPU pipelines remains fragile—e.g., `beetle-psx-libretro#977` (Jul 2026) documents spontaneous garbage textures and polygons whenever Run-Ahead or Preemptive Frames is active during rapid button mashing.
- **Audio Latency Desync (~32ms)**: Even when visual latency hits `< 16ms`, software emulators on modest hardware (RPi5/mini-PCs) often need ~32ms (2 frames) of audio buffering to avoid underruns—decoupling jump/hit sound effects from frame-1 animation and subtly degrading game feel compared to MiSTer FPGA.

## Cross-Platform, Wasm & Android Implications

- Software hosts on Linux (DRM/KMS + Vulkan + PipeWire/JACK/ALSA), Windows (WASAPI), and Android (Vulkan + lock-free AAudio) must co-optimize **late input polling + 2-image swapchains + sub-10ms audio buffers** instead of relying on rollback hacks to paper over host buffering.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade Host Design (`#28437`)**: Because we write the ROC Arcade games ourselves, we never need Run-Ahead rollback to mask internal game lag—keep game input-to-state response strictly **0-to-1 frame**, poll input right before simulation tick, target 2-frame swapchains, and pair with low-latency audio (ALSA/WASAPI/AAudio) to beat typical software-emulator feel out of the box.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: RetroArch `1.21.0` (`2025-04-29`), Vulkan/DRM-KMS swapchains (`2`–`4`), Frame Delay, GPU Hard Sync, and `<= 16ms` next-frame response claims are documented on `retroarch.com/latency.html`; `beetle-psx-libretro#977` (`2026-07-19`) documents 3D Run-Ahead graphical glitches; variable-delay artifacts and 32ms audio-buffer trade-offs vs. MiSTer FPGA are documented in community MiSTer/RetroArch latency reports (Mar 2025).

## Primary Citations

- [RetroArch — Latency Engineering & Release 1.21.0](https://www.retroarch.com/latency.html)
- [GitHub — beetle-psx-libretro#977: Run-Ahead / Preemptive Frames 3D Glitches (Jul 19, 2026)](https://github.com/libretro/beetle-psx-libretro/issues/977)
- [MiSTer FPGA Community — Run-Ahead Variable Delay & Audio Latency Analysis (Mar 13, 2025)](https://www.reddit.com/r/MiSTerFPGA/comments/1jad0f8/rant_runaheadpreemptive_frames_are_trash_and_you/)
