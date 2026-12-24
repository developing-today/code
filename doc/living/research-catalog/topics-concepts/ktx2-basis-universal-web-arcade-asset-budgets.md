# KTX2 + Basis Universal GPU Texture Compression & Sub-100 MB Web Arcade Asset Budgets

- **Slug**: `ktx2-basis-universal-web-arcade-asset-budgets`
- **Category**: `topics-concepts`
- **Lane**: `lane-1 (games-and-engines)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [Mobile & Browser WebGPU Arcade Distribution (2026)](./mobile-webgpu-browser-arcade-distribution-2026.md)
  - [Babylon.js & PlayCanvas Native WebGPU Engines](../software-tools/babylonjs-playcanvas-native-webgpu-engines.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## Overview

Browser and mobile WebGPU games face a dual bottleneck: network download size (players abandon loading screens above 100–200 MB, and much earlier for casual arcade titles) and mobile GPU VRAM ceilings (where uncompressed PNG/RGBA8 sprite atlases trigger iOS Safari tab termination). **KTX2** containers with **Basis Universal** supercompressed textures (`ETC1S` / `UASTC`) have become the 2026 standard for streaming GPU-compressed textures across desktop (`BC7`) and mobile (`ASTC`) WebGPU devices.

## Initial Verified Findings (Late 2026)

- **Universal Transcoding**: A single KTX2 asset hosted on Cloudflare R2 transcodes client-side (via Wasm transcoder in a Web Worker) directly into native hardware GPU block formats without ever expanding to uncompressed RGBA8 in VRAM.
- **Asset Discipline**: Pairing KTX2 textures with procedural audio (`id-audio-mml` / WebAudio) keeps rich 2D/3D arcade games well below 5–15 MB initial transfer.

## Open Questions for Deep Research (`r2`)

1. Measure `UASTC` vs. `ETC1S` visual artifacts on crisp pixel-art sprites and UI fonts (where lossless PNG/indexed palettes may still beat lossy block compression).
2. Benchmark Wasm KTX2 transcoder startup latency and memory overhead on mid-range Android Chrome and iOS Safari 18.2.

## Primary Links

- [WebGPU and the Return of Browser-Based Indie Games in 2026 (StraySpark Studio)](https://www.strayspark.studio/blog/webgpu-browser-indie-games-2026)
