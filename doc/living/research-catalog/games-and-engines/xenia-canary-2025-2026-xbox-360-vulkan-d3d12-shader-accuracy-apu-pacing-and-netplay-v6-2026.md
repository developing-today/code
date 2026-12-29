# Xenia Canary (`2025`–`Dec 2026`) & Netplay `v6.0.0`: Xbox 360 Vulkan/D3D12 Accuracy, APU Pacing, and Community Online Session Preservation

- **Tier**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Starter (`r1`)**: [Xenia Canary GPU Accuracy and Netplay v6 Session Patterns for ROC Arcade](./starter-xenia-canary-gpu-accuracy-and-netplay-v6-session-patterns-for-roc-arcade-2026.md)
- **Related Catalog Entries**:
  - [RPCS3 2025–2026 80% Playable, Namco System 357/369 & RSX Rearchitecture](./rpcs3-2025-2026-80pct-playable-namco-system-357-369-arcade-rsx-rearchitecture-and-arm64-atomics-2026.md)
  - [shadPS4 v0.8–v0.21 x86 Direct Exec, GCN Vulkan & sceNet P2P](./shadps4-v08-to-v021-2025-2026-ps4-x86-direct-exec-gcn-vulkan-scenet-p2p-and-rosetta2-2026.md)
  - [Flycast v2.5–v2.7 Dreamcast/NAOMI GGPO & DCNet](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)

## Executive Summary

**Xenia Canary** (`xenia-canary/xenia-canary`, BSD-3-Clause/MIT-adjacent research fork of `xenia-project/xenia`) is the primary active Xbox 360 emulator, shipping continuous rolling experimental builds for **Windows and Linux** through late December 2026 (`7dc8aa4`, Dec 22, 2026) alongside a companion `game-patches` repository and community **Xenia Canary Netplay** (`AdrianCassar/xenia-canary`, up to **`v6.0.0`**) ([Xenia Canary GitHub](https://github.com/xenia-canary/xenia-canary); [Xenia Canary Releases](https://github.com/xenia-canary/xenia-canary/releases); [Xenia Canary Releases Mirror](https://xenia-manager.github.io/xenia-canary-releases)). While Xenia's core PowerPC-to-x86 JIT and Xenos GPU translation remain formidable, late-2026 engineering focused heavily on **Vulkan/D3D12 shader/depth edge cases**, **exact APU frame pacing**, **Linux CI/GTK parity**, and **300+ title online/system-link Netplay preservation**.

## Late-2026 Engineering Highlights (`xenia-canary` + Netplay `v6.0.0`)

| Subsystem                    | Verified Dec 2026 Changes & Architecture                                                                                                                                                                                                                                                                                                                                                            | Operational Trade-Off / Failure Mode                                                                                                   |
| :--------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------- |
| **GPU (Vulkan & D3D12)**     | Vulkan vertex shader rounding toward zero (`898422c`), `unorm24` on `float32` shader depth bias (`7247cf8`), per-corner patches for control-point indexed tessellation (`f60fa20`), rectangle-list depth clamping to `0..1` without user clip planes (`a7249af`, `a93a9a1`), `MipMaxLevel` for inverted mip ranges (`dad0401`), vertex buffers fetched by pixel shaders marked resident (`fc87e02`) | Xenos GPU quirks (eDRAM, custom tessellation, `4:2:2` texture loads `912a647`) mean Vulkan and D3D12 still diverge on edge-case titles |
| **CPU, Memory & Kernel/XAM** | Guarded pre-relocation function execution (`7dc8aa4`), fixed double `vE0000000` MMIO offset (`7db3709`), `PhysicalHeap` physical-address alignment checks (`1aeaada`), direct built-in object allocation in `ObCreateObject` (`52e5235`), non-UTF-8 content/object/launch path exception fixes (`1f42b6c`, `36821a7`, `a7c5275`)                                                                    | Non-UTF-8 legacy console filesystems routinely crash naive modern C++/Rust wrappers unless treated as raw byte paths                   |
| **APU Audio Pacing**         | Exact **`16000/3 us`** (~5.333 ms) audio pump interval (`ff7fc3b`) and XMA packet-header loop-end guard (`886f7ec`)                                                                                                                                                                                                                                                                                 | Sub-millisecond drift in audio pump timing causes audible crackle/desync on rhythm and arcade shooters                                 |
| **Linux & Build Hygiene**    | Dynamic `libgcc` linking in Linux CI (`c9e339c`), GTK cursor auto-hide (`404247f`), compiler output caching (`81cadf3`); upstream README still explicitly seeks strong Linux porting contributors                                                                                                                                                                                                   | Linux support lags Windows D3D12 in stability; huge log file sizes remain an open upstream pain point                                  |
| **Netplay (`v6.0.0`)**       | `AdrianCassar/xenia-canary` Netplay supports **300+ games** with `XSessionArbitration`, System Link discovery, UPnP permanent-lease routers, virtual-LAN interface binding, persistent console MAC addresses (fixing imported Halo 3 saves), Gamerpics, and **Discord Rich Presence + Discord Invites** ([Netplay Releases](https://github.com/AdrianCassar/xenia-canary/releases))                 | Depends on external `Xenia-WebServices` session backend + UPnP/VLAN port forwarding (unlike pure P2P Iroh/GGPO relays)                 |

_Sources: [Xenia Canary Releases](https://github.com/xenia-canary/xenia-canary/releases), [Xenia Canary Releases Mirror (Dec 2026)](https://xenia-manager.github.io/xenia-canary-releases), [AdrianCassar/xenia-canary Netplay Releases](https://github.com/AdrianCassar/xenia-canary/releases)._

## Concrete Relevance to ROC Arcade Catalog (`#28437`)

1. **Exact Audio Pump Pacing**: Adopt Xenia's rational-interval audio pacing (`16000/3 us` pattern) rather than rounded integer milliseconds in `roc-arcade-program` host audio loops to prevent cumulative drift.
2. **Discord Invite & Rich Presence Session Handshake**: Xenia Netplay `v6.0.0`'s Discord Invite + virtual-LAN binding + persistent-identity model is a strong UX reference for zero-friction multiplayer joining in ROC Arcade (paired with Iroh relays instead of UPnP).
3. **Byte-Safe Asset & Save Paths**: Treat external cartridge/save filenames as arbitrary byte sequences with lossy UTF-8 display fallbacks so non-UTF-8 archives never crash the launcher.

## Primary Sources

- [xenia-canary/xenia-canary — GitHub Repository](https://github.com/xenia-canary/xenia-canary)
- [xenia-canary/xenia-canary — GitHub Releases (Dec 2026)](https://github.com/xenia-canary/xenia-canary/releases)
- [Xenia Canary Releases Mirror (Dec 5–22, 2026 Changelogs)](https://xenia-manager.github.io/xenia-canary-releases)
- [AdrianCassar/xenia-canary — Netplay `v1.0`–`v6.0.0` Releases](https://github.com/AdrianCassar/xenia-canary/releases)
