---
slug: roc-arcade-deterministic-save-state-preemptive-frames
title: "Evaluating Deterministic Save-State Snapshots & Preemptive Frames for #28437 ROC Arcade"
category: arcade-systems
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - retroarch-run-ahead-preemptive-frames-vs-mister-fpga-latency-2026.md
---

# Evaluating Deterministic Save-State Snapshots & `Preemptive Frames` for `#28437` ROC Arcade

## Starter Summary

Applies [`RetroArch` `Preemptive Frames` and audio/frame-delay latency budgets](retroarch-run-ahead-preemptive-frames-vs-mister-fpga-latency-2026.md) to pure-functional `#28437` ROC Arcade cartridges (where immutable state makes rollback and replay nearly free).

## Key Questions for `r2` Promotion

1. **Audio Latency Budget**: Target `<= 32 ms` desktop and `<= 64 ms` Android audio ring buffers without dropouts.
2. **State Serialization Cost**: Measure per-frame snapshot overhead for instant rewind, netcode rollback, and optional 1-frame preemptive replay.

## Primary Citations

- [Fun-Esports — Cutting Input Lag on a Retro Console (Aug 30, 2026)](https://fun-esports.com/en/blogs/consoles-portables-retro/reduire-la-latence-console-retro-reglages)
