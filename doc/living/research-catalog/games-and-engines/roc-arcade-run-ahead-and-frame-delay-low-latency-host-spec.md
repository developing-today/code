---
slug: roc-arcade-run-ahead-and-frame-delay-low-latency-host-spec
title: "Specifying Run-Ahead, Preemptive Frames & Frame Delay for the ROC Arcade (#28437) Host"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md
---

# Specifying Run-Ahead, Preemptive Frames & Frame Delay for the `ROC Arcade` (`#28437`) Host

## Starter Summary

Adapts [`RetroArch`/`libretro` Preemptive Frames, Two-Instance Run-Ahead, and Frame Delay](retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md) to pure-Roc `ROC Arcade` (`#28437`) cartridges with deterministic linear-memory snapshots.

## Key Questions for `r2` Promotion

1. **Audio Isolation**: Confirm whether pure-Roc audio synthesis commands can be suppressed cleanly during silent run-ahead frames without needing a second Wasm instance.
2. **Auto Frame Delay**: Disable Frame Delay automatically when the host detects VRR (`G-Sync`/`FreeSync`) or browser `requestAnimationFrame` pacing.

## Primary Citations

- [Libretro Official Docs — `RetroArch` Run-Ahead](https://docs.libretro.com/guides/runahead/)
