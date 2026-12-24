# RPCS3 (2025–2026): 80% PS3 Playable Milestone, Namco System 357/369 Arcade Preservation, RSX Re-Architecture & ARM64 Atomic Contention

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`, `lane1-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Sources**:
  - [RPCS3 — Overview & Compatibility Milestones (`0.0.39`, Oct 2026)](https://en.wikipedia.org/wiki/RPCS3)
  - [RPCS3/rpcs3 GitHub Engineering Tasks & Issues (`#17876`–`#20200`, Dec 2025 – Dec 2026)](https://github.com/RPCS3/rpcs3/labels/Enhancement)
  - [Batocera Linux Changelog (Dec 2026 — RPCS3 & Namco System 357/369)](https://github.com/batocera-linux/batocera.linux/blob/master/batocera-Changelog.md?plain=1)
  - [Arcade Punks — Namco System 357 & 369 Arcade Emulation via RPCS3 Fork (Sep 21, 2025)](https://www.arcadepunks.com/teknoparrot-unlocks-namco-system-357-369-games/)

## Executive Summary

**RPCS3** (C++, OpenGL/Vulkan, x86-64 and ARM64) crossed a landmark preservation threshold on **October 21, 2026**, with **80% of the PlayStation 3 library classified as "Playable"** end-to-end. Beyond home consoles, RPCS3 has become the engine behind **Namco System 357 and 369 arcade preservation** (now integrated into Batocera as of December 2026 and TeknoParrot's custom fork). Across late 2025 and December 2026, core engineering centered on retiring legacy Intel TSX (Nov 17, 2025), re-architecting the **RSX GPU surface cache and Vulkan submission pipeline**, consolidating LLVM SPU caches, and diagnosing severe **ARM64 16-byte atomic LL/SC contention** on Apple Silicon.

## 2025–2026 Architecture & Performance Engineering

| Focus Area                    | Tracking Issue / Milestone             | Technical Detail                                                                                                                                                                                                               |
| :---------------------------- | :------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Compatibility & Baselines     | Oct 21, 2026 / Nov 17, 2025            | **80% PS3 library Playable**; removed unmaintained Intel TSX; OS baselines Windows 10+, macOS 14.4+, Linux 6.6+, FreeBSD 13.5+                                                                                                 |
| RSX GPU Re-Architecture       | `#20200`, `#19813`, `#18217`, `#17876` | Ongoing RSX structural refactor (Dec 2026), surface-cache memory management (`#19813`), eliminating GPU `transfer -> compute -> transfer` antipatterns (`#18217`), and ensuring Vulkan queues stay continuously fed (`#17876`) |
| ARM64 / Apple Silicon Atomics | `#19759` (Oct 7, 2026)                 | Native ARM64 builds (shipped Sep 2024) still emit LL/SC loops for 16-byte `compare_exchange`/`exchange` on RSX offload queues—causing contention that **halves or worse FPS in _GTA IV_ on Apple Silicon**                     |
| SPU LLVM Cache Hygiene        | `#18561` (Apr 2026)                    | Consolidating Safe and Mega SPU LLVM caches into a single file to prevent user-induced cache desync and recompilation stutter                                                                                                  |

## Namco System 357 & 369 Arcade Preservation (2025–2026)

Because Namco's **System 357** and **System 369** arcade boards are built directly on PlayStation 3 Cell/RSX hardware, RPCS3's maturing accuracy unlocked major late-2000s/2010s arcade cabinets—including _Tekken Tag Tournament 2 Unlimited_, _Dragon Ball Zenkai Battle_, _Taiko No Tatsujin: Green Version_, _Deadstorm Pirates Special_, and _Dark Escape 4D_. While TeknoParrot introduced automated zero-config System 357/369 launching via a custom RPCS3 fork in September 2025, mainline Linux arcade frontends like **Batocera** integrated System 357/369 support directly on top of December 2026 RPCS3 builds.

## Relevance to `developing-today/code` & ROC Arcade (`#28437`)

RPCS3's 2026 engineering backlog surfaces two universal performance lessons for any high-throughput Rust/Zig/C++ game host targeting both x86-64 and ARM64 (Apple Silicon / Android):

1. **16-Byte Atomic Contention on ARM64**: Lock-free queues relying on 128-bit CAS (`cmpxchg16b` on x86-64) can catastrophically regress on ARM64 if compiled down to LL/SC loops instead of LSE2/single-word ring buffers.
2. **GPU Pipeline Feeding & Surface Caching**: Avoiding `transfer -> compute -> transfer` round-trips and keeping Vulkan command buffers fed is decisive for frame pacing.

## Related Research

- Starter synthesis: [RPCS3 ARM64 LL/SC Contention & RSX Surface-Cache Lessons for ROC Arcade Hosts](./rpcs3-arm64-llsc-contention-and-rsx-surface-cache-lessons-for-roc-arcade-hosts-2026.md)
- Companion arcade/console emulators: [PCSX2 (`2.4`–`2.8`, Namco System 246)](./pcsx2-24-to-28-qt6-wayland-gs-shaders-namco-system-246-and-failure-modes-2026.md) and [Dolphin (`2603`–`2609`, Triforce Arcade)](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
