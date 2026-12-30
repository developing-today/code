# RPCS3 ARM64 LL/SC Contention & RSX Surface-Cache Lessons for ROC Arcade Hosts

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`, `lane1-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`, `Refs #28437`

## Core Question

What cross-architecture performance pitfalls from **RPCS3's 2026 RSX & ARM64 engineering** should inform ROC Arcade's native Rust/Zig/WebGPU host on Apple Silicon and Android ARM64?

## Key Guardrails

1. **Avoid 128-Bit Lock-Free Queues on ARM64**: RPCS3 `#19759` showed that 16-byte `compare_exchange` LL/SC loops on GPU offload queues can cut frame rates in half on Apple Silicon. Keep ROC Arcade's render-submission queues single-producer/single-consumer (64-bit atomic indices) or coarse-batched.
2. **Eliminate `transfer -> compute -> transfer` Round-Trips**: Following RPCS3 `#18217` and `#17876`, keep 2D sprite/CRT shader passes GPU-resident and pre-warm pipeline caches at cartridge load to eliminate mid-frame stutter.

## Related Research

- Primary deep dive: [RPCS3 (2025–2026): 80% PS3 Playable, Namco System 357/369, RSX & ARM64 Atomics](./rpcs3-2025-2026-80pct-playable-namco-system-357-369-arcade-rsx-rearchitecture-and-arm64-atomics-2026.md)
- Companion console/arcade hosts: [PCSX2 (`2.4`–`2.8`, Namco System 246)](./pcsx2-24-to-28-qt6-wayland-gs-shaders-namco-system-246-and-failure-modes-2026.md) and [Dolphin (`2603`–`2609`, Triforce Arcade)](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
