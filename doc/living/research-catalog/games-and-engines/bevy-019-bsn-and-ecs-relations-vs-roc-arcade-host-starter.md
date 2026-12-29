---
title: "Bevy 0.19 BSN & ECS Relations vs. ROC Arcade Host (Starter)"
lane: "games-and-engines"
batch: "lane1-b062"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
---

# Bevy 0.19 BSN & ECS Relations vs. ROC Arcade Host (Starter)

> **Status**: `r1` starter draft seeded from [Bevy 0.18 to 0.20 (Jan–Oct 2026) Refresh](./bevy-018-to-019-2026-bsn-scenes-webgpu-and-ecs-relations-refresh-2026.md).

## Goal
Assess whether **Bevy `0.19`–`0.20`** (specifically **`bsn!` composable scenes**, **`EditableText`/`Lazy Menu`/App Settings**, **system panic catching**, and **UASTC/ASTC WebGPU texture compression**) should serve as the reference desktop/WebGPU shell for ROC Arcade tools and cartridge inspection—building on [Fyrox 1.0 vs Bevy 0.20 & Godot 4.7 for ROC Arcade Tools](./fyrox-10-vs-bevy-020-and-godot-47-for-roc-arcade-tools.md).

## Open Design Questions
- Measure compile-time and Wasm/WebGPU bundle-size overhead of a minimal Bevy `0.20` shell using Cargo feature collections introduced in `0.18`.
- Test routing cartridge-host panics through Bevy `0.20`'s fallback error handler to keep the arcade menu alive when a guest scene faults.
- Evaluate `bsn!` scene patching for declarative cabinet/overlay layouts (HUD telemetry, controller remapping, shader presets).
