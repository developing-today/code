---
slug: retroarch-run-ahead-preemptive-frames-vs-mister-fpga-latency-2026
title: "RetroArch Run-Ahead & Preemptive Frames vs. MiSTer FPGA (2025–2026): Deterministic Save-State Rollback & Latency Budgets"
category: arcade-systems
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-arcade-deterministic-save-state-preemptive-frames.md
  - ../crosscutting/latency-ladder.md
---

# `RetroArch` `Run-Ahead` & `Preemptive Frames` vs. `MiSTer FPGA` (2025–2026): Deterministic Save-State Rollback & Latency Budgets

## Summary

Achieving arcade-grade feel in software emulation or custom fantasy consoles requires attacking the **entire input-to-photon-and-audio latency chain**. Ranked measurements from 2025–2026 show that **`RetroArch`'s `Run-Ahead` / `Preemptive Frames`** (using deterministic save-state rollback) can match or even undercut original hardware latency—yet **audio buffers (`64–128 ms`)** and **queued GPU frames** often dominate perceived responsiveness if left at defaults.

## Architecture & Evolution

- **How `Run-Ahead` & `Preemptive Frames` Work (`fun-esports.com`, Aug 30, 2026)**:
  - **Single Instance**: Steps core logic ahead `N` frames, then reloads earlier state—cheapest RAM, risks audio state-load artifacts.
  - **Second Instance (Default)**: Keeps a second video-only core 1 frame ahead to avoid audio crackle at the cost of extra RAM/CPU.
  - **Preemptive Frames**: Replays past frames with new input _only when input changes_—the most CPU-economical mode, strictly requiring **fast, deterministic save states**.
- **Full Latency Hierarchy (Ranked by Real Gain)**:
  1. **`Run-Ahead` / `Preemptive Frames` (`1 frame` default)**: Only software tool that removes a game's _own_ internal input frames (bringing response to `<= 16 ms` next-frame).
  2. **Audio Buffer**: Default **`64 ms`** on desktop and **`128 ms`** on Android/Miyoo—frequently the single largest hidden delay in perceived responsiveness.
  3. **VSync, Max Swapchain Frames (`3 -> 2`), Hard GPU Sync & Auto Frame Delay**: Automatic Frame Delay postpones frame simulation to ~75% of the refresh interval so input is read fresher with minimal stutter risk.
  4. **Controller Polling**: RetroArch defaults to "late" polling; upgrading USB polling from 125 Hz (`8 ms`) to 1,000 Hz (`1 ms`) matters far less than a `16.7 ms` frame or `64 ms` audio buffer.
- **`MiSTer FPGA` Trade-Off (`r/MiSTerFPGA`, Mar 2025)**:
  - FPGA hardware recreation eliminates OS/compositor/driver jitter and setup complexity with zero rollback artifacts, whereas properly tuned software emulation with 1 frame of run-ahead sits within `<= 1 frame` of FPGA/original hardware at much lower hardware cost.

## Design Trade-Offs & Failure Modes

- **Exceeding Native Game Delay**: Setting `Run-Ahead` higher than a game's minimum internal delay (especially on variable-delay titles) causes visible **stutter, animation skipping, and rewinds**.
- **Non-Deterministic Cores**: Without bit-exact deterministic save states, `Preemptive Frames` automatically disables itself.

## Cross-Platform, Wasm & Android Implications

- Android audio stacks force `128 ms` default buffers to prevent crackle; low-power Linux handhelds (e.g., Anbernic RG35XX Pro) can only run `Run-Ahead` on lightweight 8/16-bit cores, whereas faster ARM chips (Retroid Pocket 5) have headroom.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade (`#28437`)**: Because pure functional Roc cartridges have **explicit, immutable state**, evaluate **[deterministic save-state snapshots, `Preemptive Frames` & tight audio buffers](roc-arcade-deterministic-save-state-preemptive-frames.md)** for sub-frame arcade responsiveness!

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Three `Run-Ahead` modes (Single Instance, Second Instance default, Preemptive Frames requiring deterministic save states), desktop `64 ms` / Android `128 ms` default audio latency, swapchain queue `3 -> 2`, Auto Frame Delay (`~75%` frame), late polling default, 125 Hz (`8 ms`) vs. 1,000 Hz (`1 ms`) polling, and `>1 frame` visual-rewind failure mode are verified from `fun-esports.com` (Aug 30, 2026) and `r/MiSTerFPGA` (Mar 13, 2025).

## Primary Citations

- [Fun-Esports — Cutting Input Lag on a Retro Console: `Run-Ahead`, `Preemptive Frames`, Audio Buffers & Frame Delay (Aug 30, 2026)](https://fun-esports.com/en/blogs/consoles-portables-retro/reduire-la-latence-console-retro-reglages)
- [`r/MiSTerFPGA` Community Analysis — `Run-Ahead` / `Preemptive Frames` vs. FPGA Native Timing (Mar 13, 2025)](https://www.reddit.com/r/MiSTerFPGA/comments/1jad0f8/rant_runaheadpreemptive_frames_are_trash_and_you/)
