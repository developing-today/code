---
created: 2026-12-21
last-modified: 2026-12-21
revision: 1
---

# Ruffle (Rust/Wasm Flash Player) & Web-Native Game Preservation Runtimes

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`
- **Related Entries:** [`playdate-pulp-1bit-handheld-architecture.md`](playdate-pulp-1bit-handheld-architecture.md), [`ux-mobile-accessibility.md`](../crosscutting/ux-mobile-accessibility.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**Ruffle** is a memory-safe Adobe Flash Player emulator written in Rust targeting native desktop and browser WebAssembly (`wgpu` / WebGL2 / Canvas2D), preserving tens of thousands of historical browser arcade games safely without NPAPI plugins.

## 2. Key Questions for Dedicated Research Run

- ActionScript 1/2/3 (AVM1/AVM2) JIT/interpreter performance in Wasm32 without SharedArrayBuffer.
- Vector tessellation (`lyon`) and `wgpu` rendering fallback hierarchy across desktop and mobile Safari.
- Lessons from Ruffle, `js-dos`, and ScummVM Wasm for long-term 5+ year runnable archive compatibility in the ROC Arcade catalog (`#28437`).
