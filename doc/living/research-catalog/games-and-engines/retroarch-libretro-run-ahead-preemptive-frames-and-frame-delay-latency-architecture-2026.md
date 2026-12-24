---
slug: retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026
title: "RetroArch (libretro) Run-Ahead, Preemptive Frames & Frame Delay: Eliminating Internal Arcade Logic Lag via In-RAM Deterministic Save States"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-arcade-run-ahead-and-frame-delay-low-latency-host-spec.md
  - picotron-beta-v030-mar-2026-lexaloffle-fantasy-workstation-480x270-userland-os-and-p64-png-carts-2026.md
---

# `RetroArch` (`libretro`) Run-Ahead, Preemptive Frames & Frame Delay: Eliminating Internal Arcade Logic Lag via In-RAM Deterministic Save States

## Summary

Modern software arcade hosts can match—or even **beat**—original CRT hardware input latency by combining three **`RetroArch` / `libretro`** techniques: (1) **Run-Ahead / Preemptive Frames** (using fast in-RAM deterministic save states to step past a game's built-in 1–2 frames of internal logic lag), (2) **Frame Delay** (sleeping until just before vblank so controller polling happens milliseconds before scanout instead of 15 ms early), and (3) **wired or dedicated `2.4 GHz` controllers** (avoiding Bluetooth jitter). Because pure-functional `ROC Arcade` (`#28437`) cartridges already produce deterministic state transitions, they get Run-Ahead and rollback netplay for free.

## Architecture & Evolution

- **Single-Instance vs. Two-Instance Run-Ahead (`docs.libretro.com/guides/runahead/`)**:
  - **Single-Instance**: Disable audio/video -> run 1 frame -> save state to RAM -> run `N-1` additional silent frames -> enable audio/video and render display frame -> load RAM state back.
  - **Two-Instance**: Primary core produces clean audio and saves state; secondary core loads state, fast-forwards `N` silent frames, and renders video—avoiding audio-buffer glitching in cores whose save states don't cleanly isolate DSP state.
  - **Preemptive Frames**: Keeps a rolling in-RAM state buffer and only re-simulates when controller input actually changes—cutting steady-state CPU burn while reusing the exact same rollback primitive as `GGPO`/`GGRS` netplay.
- **Frame Delay + Hardware Latency Stack**:
  - At `60 Hz` (`16.67 ms`/frame), a fast game core that finishes in `1 ms` wastes `15 ms` waiting for vblank if input is polled at frame start. Automatic Frame Delay defers input polling + simulation until right before scanout.
  - **Important Constraint**: Do **not** combine Frame Delay with VRR (`G-Sync`/`FreeSync`), and note that manual Frame Delay tuning disables RetroAchievements hardcore mode.

## Design Trade-Offs & Failure Modes

- **Over-Tuning `N` Causes Visual Rollback Jitter**: Measure a game's true internal lag by pausing (`P`), holding a direction, and stepping frame-by-frame (`K`) until the sprite moves—setting Run-Ahead higher than that count produces visible teleport/rollback artifacts on button press.
- **CPU & Save-State Serialization Budget**: Running `N+1` frames inside a single `16.67 ms` budget requires fast, allocation-free RAM snapshots (`RETRO_ENVIRONMENT_SET_SAVE_STATE_DISABLE_UNDO` helps curb memory overhead in `libretro`).

## Cross-Platform, Wasm & Android Implications

- Pure-Roc `wasm32` arcade cartridges with a flat linear-memory state struct (`<= 64 KB`–`256 KB`) copy state in microseconds via `memcpy`, making Preemptive Frames viable even in browser `wasm32` and mobile hosts.

## Concrete Relevance to `developing-today/code`

- **Zero-Lag `ROC Arcade` Host**: Specify **[Run-Ahead, Preemptive Frames & Frame Delay in the `ROC Arcade` (`#28437`) host runtime](roc-arcade-run-ahead-and-frame-delay-low-latency-host-spec.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Single-Instance vs. Two-Instance Run-Ahead mechanics (in-RAM save/load states, `P`/`K` frame-step tuning procedure, audio/video suppression), `RETRO_ENVIRONMENT_SET_SAVE_STATE_DISABLE_UNDO`, Frame Delay + Preemptive Frames composition, and the VRR incompatibility caveat are verified from `docs.libretro.com/guides/runahead/`, `github.com/libretro/RetroArch/blob/master/CHANGES.md`, and `r/RetroArch` technical discussions (May 2025).

## Primary Citations

- [Libretro Official Docs — `RetroArch` Run-Ahead Architecture (Single-Instance & Two-Instance Modes)](https://docs.libretro.com/guides/runahead/)
- [GitHub — `libretro/RetroArch` `CHANGES.md` (`libretro` Save-State & Run-Ahead Latency Stats)](https://github.com/libretro/RetroArch/blob/master/CHANGES.md)
- [Reddit `r/RetroArch` — Frame Delay, Preemptive Frames & VRR Interaction Breakdown (May 20, 2025)](https://www.reddit.com/r/RetroArch/comments/1kqaoxd/is_the_crt_beam_simulatior_shader_a_frame_slice/)
