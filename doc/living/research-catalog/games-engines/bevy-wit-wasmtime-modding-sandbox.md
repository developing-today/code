---
slug: bevy-wit-wasmtime-modding-sandbox
title: "Sandboxed Game Modding & Plugins with WIT + wasmtime (Bevy Ecosystem Pattern)"
category: games-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-016-to-018-ecs-relationships-gpu-driven-rendering-2026.md
---

# Sandboxed Game Modding & Plugins with `WIT` + `wasmtime` (Bevy Ecosystem Pattern)

## Starter Summary

Investigates the `WIT` (WebAssembly Interface Types) + `wasmtime` plugin pattern highlighted in the [Bevy `0.16` ecosystem (_Settletopia_)](bevy-016-to-018-ecs-relationships-gpu-driven-rendering-2026.md) for safe, statically typed user mods and game extensions.

## Key Questions for `r2` Promotion

1. **Per-Frame Call Overhead**: Measure `wasmtime` Component Model host-call latency when invoking mod hooks at `60 Hz`.
2. **Resource Fueling**: Document instruction-fuel and memory-cap limits so rogue community mods cannot freeze the main loop.

## Primary Citations

- [This Week in Bevy — Settletopia `WIT`/`wasmtime` Modding Showcase (Mar 24, 2025)](https://thisweekinbevy.com/issue/2025-03-24-016-release-candidate-bevy-lint-02-and-more-game-demos)
