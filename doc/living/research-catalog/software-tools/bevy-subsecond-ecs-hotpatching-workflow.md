---
slug: bevy-subsecond-ecs-hotpatching-workflow
title: "Bevy + Dioxus subsecond Rust ECS Hotpatching for Rapid Arcade Iteration"
category: software-tools
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-017-to-019-solari-headless-ui-hotpatch-2026.md
---

# Bevy + Dioxus `subsecond` Rust ECS Hotpatching for Rapid Arcade Iteration

## Starter Summary

Introduced in [Bevy `0.17`](bevy-017-to-019-solari-headless-ui-hotpatch-2026.md), integrating Dioxus's **`subsecond`** binary hotpatcher enables live-reloading Rust ECS systems without restarting the running game—cutting gameplay-tuning loops from seconds to sub-second.

## Key Questions for `r2` Promotion

1. **Supported Edit Boundaries**: Document which Rust changes hotpatch cleanly (system bodies, constants) vs. require full restart (struct layout/component schema changes).
2. **Pair with `wild` Linker**: Benchmark `subsecond` + `wild` on Linux Nix dev shells for ROC Arcade prototyping.

## Primary Citations

- [Bevy 0.17 — Rust Hotpatching with Dioxus subsecond](https://bevy.org/news/bevy-0-17/)
