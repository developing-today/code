# Picotron 0.3 Beta (2026 Refresh): Splore, `podnet://` Cloud Storage, BBS Highscores & 64-Bit Workstation Constraints

- **Slug**: `picotron-03-beta-2026-splore-bbs-highscores-and-64bit-workstation-refresh`
- **Category**: Fantasy Workstations, Sandboxed Cartridges & Cloud-Synced Retro Ecosystems
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Picotron `podnet://`, `Anywhen` & Sandboxed Tooltray Lessons for ROC Arcade Starter](./picotron-podnet-anywhen-and-tooltray-for-roc-arcade-starter.md)
  - [ROC Arcade Picotron-Style Instruction Budget & POD Saves](./roc-arcade-picotron-style-instruction-budget-and-pod-saves.md)
  - [Starter: PICO-8 Splore Cache Prefetching & Untrusted Cartridge Sandboxing for ROC Arcade (2026)](./starter-pico-8-splore-cache-prefetching-and-untrusted-cartridge-sandboxing-for-roc-arcade-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary (What Changed Since Prior Coverage)

Lexaloffle's fantasy workstation **Picotron** graduated from Alpha (Mar 14, 2024) to **Beta (`v0.3.0`, Mar 14, 2026; latest `0.3.0d2`)**, following two pivotal transitional releases: **`0.2.1`** (Oct 2025: `Anywhen` time-travel filesystem, non-blocking `fetch()`, custom mainloops) and **`0.2.2`** (Jan 2026: **Splore** BBS cartridge browser in the pause menu + native host/headless window exports) ([Picotron Roadmap](https://www.lexaloffle.com/picotron.php?page=roadmap), [Picotron — Wikipedia](https://en.wikipedia.org/wiki/Picotron)). The `0.3` Beta cycle introduces **`podnet://`** user-scoped public cloud storage for sandboxed apps, **BBS highscores**, cross-platform **WebSockets** for exports and BBS carts, expanded **PFX6416** PCM/SFX instruments, and **custom HTML/Wasm export templates with touch controls**.

## 2. Picotron 0.2.1 → 0.3 Beta Architecture Evolution

| Milestone                            | Key Additions                                                                                                                                                                                                                                                                                                                                   | Architectural Significance for Sandboxed Arcade Hosts                                                                                                                                                                                    |
| ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.2.1` (Oct 2025)**               | **`Anywhen`** (fetch files/directory listings from any point in time), filesystem sandboxing/mounting hardening, cart-level unsaved-change guards, non-blocking `fetch()` & `send_message()`                                                                                                                                                    | Time-travel VFS provides built-in crash/edit recovery without external git tooling ([Picotron Roadmap](https://www.lexaloffle.com/picotron.php?page=roadmap))                                                                            |
| **`0.2.2` (Jan 2026)**               | **Splore** (integrated BBS cartridge browsing & favorites in pause menu) + **Native Windows** (export carts as standalone native host windows or headless processes)                                                                                                                                                                            | Closes the discovery gap with PICO-8 while enabling headless automation and standalone distribution ([Picotron Roadmap](https://www.lexaloffle.com/picotron.php?page=roadmap), [Wikipedia](https://en.wikipedia.org/wiki/Picotron))      |
| **`0.3` Beta (Mar 2026, `0.3.0d2`)** | **BBS highscores**, **`podnet://`** (user-wise public cloud storage for sandboxed apps), **WebSockets** (exports & BBS carts), extra fullscreen modes (`320x180`, `240x180`), `create_gui` GUI Builder, `PFX6416` PCM/SFX instruments + audio sockets, custom HTML templates with touch controls, experimental **Stickers** tagging/bookmarking | Demonstrates how to grant untrusted cartridges narrow network/storage capabilities (`podnet://`, WebSockets, highscores) without exposing the host filesystem ([Picotron Roadmap](https://www.lexaloffle.com/picotron.php?page=roadmap)) |

## 3. Design Trade-Offs, Constraints & Cross-Platform Implications

- **64-Bit-Only Host Floor**: Unlike PICO-8, Picotron in 2026 is **64-bit only** because its Lua 5.4 runtime and workstation APIs rely heavily on 64-bit floating-point values; emulating 64-bit floats on 32-bit retro handhelds adds unacceptable performance and complexity penalties ([Wikipedia](https://en.wikipedia.org/wiki/Picotron)).
- **Sandboxed Tooltray & Capabilities**: Running untrusted BBS carts and desktop tooltray widgets inside a capability-bounded virtual OS (`bbs://`, `podnet://`, isolated drive mounts) avoids raw host-OS exposure while preserving a hackable live environment.
- **Wasm & Mobile Export**: The HTML exporter bundles a `.wasm` runtime + cartridge with custom HTML templates and touch controls, directly addressing mobile/browser playability without native Android/iOS builds.

## 4. Relevance to ROC Arcade Catalog (`#28437`) & `id`

- **Capability-Scoped Cloud Mounts (`podnet://` → `id` Graph)**: Picotron's `podnet://` user-wise public storage and BBS highscores map directly onto `id`'s capability-gated public discovery, leaderboards (`m2b`), and replay mirrors—proving that sandboxed games only need a tiny, typed storage/score surface rather than arbitrary HTTP.
- **Pause-Menu Catalog & Headless Export**: Combining `0.2.2` Splore-in-pause-menu browsing with headless native execution aligns closely with ROC Arcade's catalog launcher and deterministic CI replay harness.
- **64-Bit Numeric Discipline**: For ROC Arcade cartridges targeting both 64-bit desktops and Wasm/mobile, keeping deterministic gameplay state in fixed-point or explicit 32/64-bit types avoids platform-specific float divergence.

## 5. Primary Citations

- [Picotron Official Roadmap — Lexaloffle](https://www.lexaloffle.com/picotron.php?page=roadmap)
- [Picotron — Wikipedia (updated 2026)](https://en.wikipedia.org/wiki/Picotron)
