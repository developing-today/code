---
slug: retroarch-runahead-preemptive-frames-vs-fpga-hardware-latency-2026
title: "Retro Input Latency Engineering (2026): RetroArch Run-Ahead & Preemptive Frames vs. Dual-FPGA (Analogue Pocket openFPGA 370 Cores & ModRetro M64)"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md
---

# Retro Input Latency Engineering (2026): `RetroArch` Run-Ahead & Preemptive Frames vs. Dual-FPGA (`Analogue Pocket` `openFPGA` 370 Cores & `ModRetro M64`)

## Summary

Achieving crisp, arcade-grade input response comes down to eliminating _both_ **internal game-logic lag** and **host OS/GPU swapchain lag**. In 2026, two proven paradigms lead the field: **software rollback latency removal** (**`RetroArch` Run-Ahead** & **Preemptive Frames** + Vulkan swapchain `1` / Frame Delay / Hard GPU Sync, achieving **`<= 16 ms` next-frame response**—even faster than real hardware on a CRT) versus **cycle-accurate FPGA hardware** (**`Analogue Pocket`** dual-FPGA with **`370` `openFPGA` cores** as of Nov 2026, **`Analogue 3D`**, and open-firmware **`ModRetro M64`** released Jul 28, 2026).

## Architecture & Evolution

- **Software Rollback Latency Elimination (`RetroArch` / `libretro`)**:
  - Classic games often bake in 1–2 frames of internal input lag (`Super Mario Bros.` NES = 1 frame; `Super Mario World` SNES = 2 frames).
  - **Single-Instance Run-Ahead**: Runs 1 frame headless -> RAM save-state -> runs $N$ additional headless frames -> renders the target future frame -> loads RAM state back.
  - **Two-Instance Run-Ahead**: Primary core handles audio + state save; secondary core loads state and fast-forwards video only (works around save-state quirks on some cores, though incompatible with certain FBNeo/Genesis Plus GX optimizations).
  - **Preemptive Frames Mode**: Continuously maintains speculative future frames and only re-simulates when controller input actually changes—cutting CPU load sharply on steady-input frames compared to classic Run-Ahead.
  - Paired with **Vulkan low max-swapchain (`1`–`3`)**, **Hard GPU Sync**, and **DRM/KMS** on Linux, total software latency reaches `0–16 ms` (~`8 ms` avg at `60 Hz`).
- **Hardware-Level FPGA Preservation (2025–2026)**:
  - **`Analogue Pocket` (`openFPGA`, Nov 2026 review)**: Uses _two_ FPGAs—an Intel/Altera **Cyclone V** (`49K` LEs, `3.4 Mbit` BRAM) for user cores + an immutable **Cyclone 10** driving the `47–62 Hz` variable-refresh LCD and original-hardware scaling—backed by `64 MiB` SDRAM, `32 MiB` dual-bus PSRAM (which also stores Sleep save-states!), and `256 KiB` `55 ns` async SRAM, with **370 community `openFPGA` cores** cataloged as of Nov 2026.
  - **2025–2026 N64 & Open-Hardware FPGAs**: `Analogue 3D` (Nov 18, 2025, Cyclone 10 GX, closed firmware) vs. **`ModRetro M64`** (Jul 28, 2026, AMD Artix UltraScale+, **open-source firmware**) and open-hardware handheld **`Game Bub`**.

## Design Trade-Offs & Failure Modes

- **Over-Tuning Run-Ahead Causes Visual Stutter**: Setting Run-Ahead frames higher than a game's _shortest_ internal lag frame causes visible rollback/teleport glitches on button press.
- **FPGA Cost & Core Ceiling**: FPGAs deliver `<1 ms` circuit-level timing and real-cartridge I/O (including link cables), but cost `$200–$250+` and cap out below modern 3D consoles (whereas software emulation covers up to Wii/PS2+).

## Cross-Platform, Wasm & Android Implications

- For native/Wasm **`#28437` ROC Arcade** games, we control the engine itself—so we can eliminate internal game-logic lag _by design_ (polling inputs immediately before `step()` -> `render()` in the same frame!) rather than burning 2–3x CPU on Run-Ahead!

## Concrete Relevance to `developing-today/code`

- **`#28437` ROC Arcade Latency Target**: Formalize a **[zero-internal-lag input pipeline & swapchain policy for `#28437` ROC Arcade](zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `RetroArch` Single/Two-Instance Run-Ahead mechanics, Preemptive Frames mode (`#18947`, Apr 17, 2026), `<= 16 ms` next-frame response, `Analogue Pocket` dual-FPGA architecture (`Cyclone V` `49K` LE + `Cyclone 10`, `64 MiB` SDRAM / `32 MiB` PSRAM / `256 KiB` SRAM, `370` `openFPGA` cores scanned Nov 2026), `Analogue 3D` (Nov 18, 2025), and `ModRetro M64` (Jul 28, 2026, open-source firmware) are verified from `docs.libretro.com`, `github.com/libretro/RetroArch`, `xtof.info` (Nov 22, 2026), `analogue.co/developer`, and `heldgames.com` (May 31, 2026).

## Primary Citations

- [Libretro Docs — `RetroArch` Run-Ahead Architecture (Single vs. Two-Instance)](https://docs.libretro.com/guides/runahead/)
- [Libretro Docs — Input Latency Mitigation (`<= 16 ms`, Swapchains, DRM/KMS)](https://docs.libretro.com/guides/latency/)
- [XtoF's Lair — 2026 Technical Review of `Analogue Pocket` (Dual-FPGA, Memory Buses & `370` `openFPGA` Cores, Nov 22, 2026)](https://www.xtof.info/Analogue-Pocket-review.html)
- [HeldGames — Best FPGA Handhelds & Consoles 2026 (`ModRetro M64`, `Analogue 3D`, `Game Bub`, May 31, 2026)](https://heldgames.com/guides/best-fpga-handhelds-2026)
