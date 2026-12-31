---
title: "Sokol-shdc WebGPU & Fragment Storage Buffers for ROC Arcade (Starter)"
lane: "games-and-engines"
batch: "lane1-b063"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "starter"
  - "sokol"
  - "sokol-shdc"
  - "webgpu"
  - "roc-arcade"
---

# Sokol-shdc WebGPU & Fragment Storage Buffers for ROC Arcade (Starter)

> **Status**: `r1` starter draft seeded from [Sokol & sokol-shdc (Oct 2026): Fragment Storage Buffers, fibs Build System & Multi-Language WebGPU Bindings](./sokol-shdc-oct-2026-fragment-storage-buffers-fibs-and-webgpu-bindings-2026.md).

## Problem Statement

A portable ROC Arcade host (`#28437`) needs one shader authoring workflow that compiles cleanly to **D3D11, Metal, GL3.3/GLES3, and WebGPU** without dragging in a heavy runtime. With `sokol-shdc`'s **Oct 11, 2026** support for fragment-stage storage buffer writes (and D3D11 UAV/RTV slot separation), **Oct 9, 2026** 32-combined-sampler validation, and **Apr 25, 2026** WebGPU/Tint optimizer output, Sokol can drive both native Zig/Rust hosts and tiny Wasm builds ([sokol-tools CHANGELOG](https://github.com/floooh/sokol-tools/blob/master/CHANGELOG.md), [floooh/sokol](https://github.com/floooh/sokol)).

## Starter Checklist

- Validate `sokol-shdc` resource budgets (max **32** resource views, **12** samplers, **32** combined texture-samplers) against a sprite-batch + CRT post-process shader pair.
- Compare `sokol-zig` + `fibs` ([floooh/fibs](https://github.com/floooh/fibs)) build ergonomics against [Sokol-Zig vs. SDL3 GPU & wgpu for ROC Arcade Host (Starter)](./sokol-zig-vs-sdl3-gpu-and-wgpu-for-roc-arcade-host-starter.md).
- Test a minimal fragment-stage storage buffer write (e.g., per-frame pixel-hit or palette-usage counter) across Metal, D3D11, and WebGPU.

## Next Steps for `r2` Promotion

- Measure Wasm binary size and startup time for a `sokol-zig` WebGPU ROC Arcade sample cartridge.
