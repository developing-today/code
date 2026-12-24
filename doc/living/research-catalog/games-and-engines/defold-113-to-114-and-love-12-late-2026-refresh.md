# Defold 1.13.0 to 1.14.2 & LÖVE 12.0 (Late-2026 Refresh): Vulkan/DX12/Metal Defaults, Editor HTTP APIs, Generational Handles & LÖVE 12 Milestone Blockers

- **Slug**: `defold-113-to-114-and-love-12-late-2026-refresh`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b053`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [Defold 1.12 (2026): 1.06 MB Wasm HTML5 Builds, WebGPU, Engine Throttling & mDNS](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)
  - [LÖVE 12.0 Milestone (2025-2026): Vulkan/Metal, Compute Shaders & HiDPI Mobile Gaps](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md)
  - [LÖVE 12 vs. Defold 1.12 & wgpu 2D Ergonomics for ROC Arcade](./love-12-vs-defold-112-and-wgpu-2d-ergonomics-for-roc-arcade.md)
  - [Defold 1.06 MB Wasm Budget & Engine Throttle for ROC Arcade](./defold-106mb-wasm-budget-and-engine-throttle-for-roc-arcade.md)
  - [Starter: Defold 1.14 Editor HTTP APIs & Generational Handles for ROC Arcade](./defold-114-editor-http-apis-and-generational-handles-for-roc-arcade.md)

## Executive Summary

Between **June and December 2026**, **Defold** shipped six major/minor releases (`1.13.0` through `1.14.2`, with `1.14.3-beta` and `1.14.4-alpha` landing December 22, 2026) that completed its transition to modern native graphics APIs by default (**Vulkan** on Android & Linux, **Metal** on macOS, **DirectX 12** on Windows), added **AI/external-agent HTTP control endpoints** (`/eval`, `/ref`, `/preview`, OpenAPI discovery) directly into the editor and debug engines, replaced raw game-object indices with **generational handles** (scaling to 1,048,576 objects/collection), and shipped **runtime vector fonts**, **multithreaded 2D physics**, **built-in H.264 MP4 recording**, and **120 Hz iOS ProMotion** ([Defold 1.13.0](https://defold.com/2026/06/22/Defold-1-13-0/), [Defold 1.14.0](https://defold.com/2026/10/12/Defold-1-14-0/), [Defold 1.14.2](https://defold.com/2026/12/10/Defold-1-14-2/), [Defold GitHub Releases](https://github.com/defold/defold/releases)).

Over the same period, **LÖVE `12.0` (Milestone #1)** reached **90% completion** (updated December 19, 2026), still holding back a final stable tag behind a focused set of physics, HiDPI, RTL text, and mobile/iOS blockers ([LÖVE Milestone #1](https://github.com/love2d/love/milestone/1)).

## Defold 1.13.0 -> 1.14.2 Release Progression (Verified)

| Release      | Date          | Headline Platform, Rendering & Tooling Changes                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------------ | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`1.13.0`** | June 22, 2026 | **Vulkan default on Android**; glTF morph targets; expanded Box2D Lua joints/fixtures API; Particle FX frustum culling; `material`/`compute` script modules; authenticated local editor `/eval` HTTP endpoint; ~354 KB smaller Android / ~576 KB smaller macOS builds; removed Collada, `asm.js`, old Live Update ([Defold 1.13.0](https://defold.com/2026/06/22/Defold-1-13-0/)).                                                                                  |
| **`1.13.1`** | Aug 17, 2026  | Light components (`LightBuffer`); instanced morph targets; SDL game controller DB by default; borderless fullscreen default; **`/ref` & `/preview` editor HTTP APIs** for external tools & coding agents; warm builds up to 19% faster; >4 GiB archives; Xcode 26.5 SDK ([Defold 1.13.1](https://defold.com/2026/08/17/Defold-1-13-1/)).                                                                                                                            |
| **`1.13.2`** | Sept 29, 2026 | Rich text markup (colors, gradients, shake/wave, inline sprites); `bullet3d` Lua API + 3D collision meshes; MSAA render targets; App Manifest exclusion of GUI/ParticleFX/Tilemap/rich text ([Defold 1.13.2](https://defold.com/2026/09/29/Defold-1-13-2/)).                                                                                                                                                                                                        |
| **`1.14.0`** | Oct 12, 2026  | **Metal default on macOS**; Xbox support; iPhone Duo readiness; **generational game object handles** (up to 1,048,576 objects/collection; `dmSDK` native ABI break); cubemap render targets; shader storage buffers (`dmGraphics`); mandatory shared Lua state; 32-bit Windows removed; ~34% lower editor resize CPU / ~25% idle CPU ([Defold 1.14.0](https://defold.com/2026/10/12/Defold-1-14-0/)).                                                               |
| **`1.14.1`** | Nov 10, 2026  | **Runtime vector font rendering** + emoji (new fonts default to Vector); native Lua DAP debugger; **built-in H.264 MP4 recording** in desktop debug builds; `action.source` input disambiguation; `window.get_reserved_areas()`; **OpenAPI discovery** on debug/headless engines; GLES 2.0/WebGL 1 excluded by default ([Defold 1.14.1](https://defold.com/2026/11/10/Defold-1-14-1/)).                                                                             |
| **`1.14.2`** | Dec 10, 2026  | **DirectX 12 default on Windows & Vulkan default on Linux**; **multithreaded 2D physics**; text on arcs/Bézier curves; layered skeletal animations; Radiance `.hdr` textures; build-time GPU vertex prep; **up to 120 Hz ProMotion on iOS**; HTML5 stale-cache archive re-download fix (`1.14.3-beta` & `1.14.4-alpha` Dec 22, 2026) ([Defold 1.14.2](https://defold.com/2026/12/10/Defold-1-14-2/), [Defold Releases](https://github.com/defold/defold/releases)). |

## LÖVE 12.0 Milestone Status (Verified Dec 19, 2026)

LÖVE `12.0` (`Milestone #1`) remains **90% complete** ([LÖVE Milestone #1](https://github.com/love2d/love/milestone/1)). Remaining open blockers directly relevant to cross-platform 2D arcade deployment include:

- **Box2D 2.4.2 Upgrade (`#2198`)**: Physics backend stabilization before locking the 12.0 ABI.
- **HiDPI & Windowing (`#2264`)**: `setMode()` HiDPI scaling edge cases.
- **Mobile Stability (`#2060`, `#2389`)**: Android `resizable=false` behavior (`#2060`) and an **iOS 27.3 crash** (`#2389`).
- **Text & Physics Edge Cases (`#1942`, `#2380`)**: Right-to-left (RTL) text layout (`#1942`) and rigid `DistanceJoint` behavior (`#2380`).

## Design Trade-Offs & Relevance to `developing-today/code` (ROC Arcade `#28437`)

1. **Agent-Native Local HTTP & OpenAPI Control Plane**: Defold `1.13.0`–`1.14.1` built a blueprint for AI-assisted game tooling: authenticated local `/eval`, `/ref`, `/preview` editor endpoints plus **OpenAPI discovery on debug/headless engines**. ROC Arcade's debug host can adopt a lightweight local HTTP/OpenAPI inspection surface so agents and CI harnesses can query entity state, trigger inputs, and capture screenshots/MP4s cleanly.
2. **Generational Handles (`1.14.0`)**: Switching from raw indices to generational handles eliminates stale-entity bugs in high-churn arcade scenes (bullets, particles, enemies) at near-zero cost — a pattern worth standardizing in ROC Arcade's entity pool helpers.
3. **Built-In Debug MP4 Capture & `action.source` Disambiguation (`1.14.1`)**: Recording H.264 clips straight from desktop debug builds simplifies visual bug reports and catalog attract-mode previews, while `action.source` disambiguates multi-controller / keyboard-vs-gamepad inputs cleanly.
4. **HTML5 Stale-Cache Resilience (`1.14.2`)**: Defold `1.14.2`'s fix for stale browser-cached archives after a new web deploy is a timely reminder for ROC Arcade's web host to content-hash cartridge bundles (`BLAKE3`/SHA-256) so players never load mismatched manifests and blobs.

## Primary Citations

1. [Defold 1.13.0 Release Notes (June 22, 2026)](https://defold.com/2026/06/22/Defold-1-13-0/) — Android Vulkan default, glTF morph targets, Box2D Lua joints/fixtures, `/eval` HTTP endpoint, binary size reductions.
2. [Defold 1.13.1 Release Notes (Aug 17, 2026)](https://defold.com/2026/08/17/Defold-1-13-1/) — `LightBuffer`, SDL controller DB default, `/ref` and `/preview` HTTP APIs, warm build speedup, >4 GiB archives.
3. [Defold 1.13.2 Release Notes (Sept 29, 2026)](https://defold.com/2026/09/29/Defold-1-13-2/) — Rich text markup, `bullet3d` Lua API, MSAA render targets, App Manifest stripping.
4. [Defold 1.14.0 Release Notes (Oct 12, 2026)](https://defold.com/2026/10/12/Defold-1-14-0/) — macOS Metal default, generational handles (1,048,576 objects/collection), Xbox, cubemaps, shader storage buffers, editor CPU wins.
5. [Defold 1.14.1 Release Notes (Nov 10, 2026)](https://defold.com/2026/11/10/Defold-1-14-1/) — Runtime vector fonts + emoji, native Lua DAP, H.264 MP4 recording, `action.source`, OpenAPI discovery on debug/headless engines.
6. [Defold 1.14.2 Release Notes (Dec 10, 2026)](https://defold.com/2026/12/10/Defold-1-14-2/) — Windows DX12 & Linux Vulkan defaults, multithreaded 2D physics, 120 Hz iOS ProMotion, HTML5 cache re-download fix.
7. [Defold GitHub Releases](https://github.com/defold/defold/releases) — `1.14.3-beta` and `1.14.4-alpha` (Dec 22, 2026).
8. [LÖVE 12.0 Milestone #1 (GitHub)](https://github.com/love2d/love/milestone/1) — 90% completion status (updated Dec 19, 2026) and open blockers (`#2198`, `#2060`, `#1942`, `#2264`, `#2380`, `#2389`).
