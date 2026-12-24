# Research Library Status — Lane 1 Batch `lane1-b061`

- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b061` (`research-library-lane1-b061-v1`)
- **Timestamp**: `2026-12-24T15:20:00Z`
- **Base Commit**: `7e9059a8d7af9385f5ccec9723b5cb46e19e038b`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Completed This Batch

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026` | Emulation Frontends & HDR Shaders | `games-and-engines` | `r2` (new) | `2026-12-24` | `2027-06-24` | `retroarch-hdr-slang-shader-pipeline-for-roc-arcade-starter`, `retroarch-and-rcheevos-121-rc-client-rvz-hashing-scrgb-hdr-and-cloudsync-2026`, `retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026` | `Refs #20785`, `Refs #28437` | RetroArch 1.22.2 HDR overhaul (RGB-maxing inverse tone mapping, scRGB HDR16, shader-visible HDR uniforms, fast single-pass HDR scanlines), aggressive Slang shader caching, on-screen preset errors, and late-2026 physics CRT chains (VCRT 1.2, Lola Retro, MWSR) | Frame-time benchmarks of VCRT 1.2 vs. fast single-pass HDR scanlines on integrated/handheld GPUs |
| `ebitengine-v210-2026-go-2d-retro-engines-purego-and-wasm-mobile-2026` | 2D Game Engines & VM Hosts | `games-and-engines` | `r2` (new) | `2026-12-24` | `2027-06-24` | `ebitengine-vmhost-guest-protocol-for-roc-arcade-starter`, `sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026`, `tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026` | `Refs #20785`, `Refs #28437` | Ebitengine v2.10.0–v2.10.7 (Sep–Dec 2026, Go 1.25+): cgo-free PureGo desktop, opt-in out-of-process `exp/vmhost` guest VM for embedding & AI-agent headless testing, `exp/shaderprecomp` (`shadercollector`), Linux `fbdev`+EGL, plus real-world OOM/TPS/Android-context-loss fixes | Headless software-renderer alternative for GPU-less CI runners |
| `picotron-03-beta-2026-splore-bbs-highscores-and-64bit-workstation-refresh` | Fantasy Workstations | `games-and-engines` | `r2` (refresh) | `2026-12-24` | `2027-06-24` | `picotron-podnet-anywhen-and-tooltray-for-roc-arcade-starter`, `roc-arcade-picotron-style-instruction-budget-and-pod-saves`, `starter-pico-8-splore-cache-prefetching-and-untrusted-cartridge-sandboxing-for-roc-arcade-2026` | `Refs #20785`, `Refs #28437` | Picotron v0.3 Beta (Mar 14, 2026; `0.3.0d2`) + 0.2.2 Splore (Jan 2026): `podnet://` user cloud storage, BBS highscores, WebSockets, `Anywhen` time-travel VFS, custom HTML/Wasm touch templates, and 64-bit-only float floor | Public `podnet://` quota/rate-limit specification and Picotron 1.0 freeze timeline |
| `retroarch-hdr-slang-shader-pipeline-for-roc-arcade-starter` | ROC Arcade Presenter | `games-and-engines` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026`, `retroarch-and-rcheevos-121-rc-client-rvz-hashing-scrgb-hdr-and-cloudsync-2026` | `Refs #20785`, `Refs #28437` | SDR-safe default CRT pass, version-keyed shader cache, and on-screen preset fallback banner | WGSL single-pass scanline prototype |
| `ebitengine-vmhost-guest-protocol-for-roc-arcade-starter` | ROC Arcade Host-Guest | `games-and-engines` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `ebitengine-v210-2026-go-2d-retro-engines-purego-and-wasm-mobile-2026`, `sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026` | `Refs #20785`, `Refs #28437` | Host-stepped guest protocol for embedded shells & AI playtests, GPU-less CI oracle, and occluded-window/TPS regression gates | Wire schema for ROC Arcade draw-command capture |
| `picotron-podnet-anywhen-and-tooltray-for-roc-arcade-starter` | ROC Arcade Sandboxing | `games-and-engines` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `picotron-03-beta-2026-splore-bbs-highscores-and-64bit-workstation-refresh`, `roc-arcade-picotron-style-instruction-budget-and-pod-saves` | `Refs #20785`, `Refs #28437` | Typed `id`-graph equivalent of `podnet://`, pause-menu Splore switcher, and touch-ready Wasm wrapper | Offline cache eviction policy for catalog cartridges |

## Newly Queued for Lane 1 (`lane1-b062+`)

- `picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026`
- `firefly-zero-zig-sdk-and-multi-language-wasm-cartridge-abi-2026`
- `godot-46-to-47-2026-webgpu-android-xr-and-jolt-physics-refresh-2026`
- `bevy-018-to-019-2026-bsn-scenes-webgpu-and-ecs-relations-refresh-2026`
