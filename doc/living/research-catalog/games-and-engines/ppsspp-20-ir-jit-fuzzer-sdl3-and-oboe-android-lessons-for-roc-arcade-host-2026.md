# PPSSPP `2.0` IR-JIT Fuzzer, SDL3, and Oboe Android Lessons for ROC Arcade Host (2026)

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Batch**: `research-library-lane1-b045-v1`
- **Last Verified**: 2026-12-23
- **Issue References**: `Refs #20785`, `Refs #28437`

## Scope & Motivation

Paired with [PPSSPP (`1.19`–`2.0.2`)](./ppsspp-119-to-202-2025-2026-xmb-lle-ir-jit-sdl3-metal-oboe-android-17-and-ad-hoc-relay-2026.md), this starter distills concrete host-shell architecture patterns from PPSSPP `2.0.x` for `roc-arcade` and `id-android`: Wayland-first SDL3 packaging, Oboe (AAudio) low-latency Android audio with OpenSL ES TV fallback, background-thread save-state serialization, and cross-architecture determinism fuzzing (x86-64 vs. ARM64 vs. Wasm).

## Key Questions for `r2` Promotion

1. **Cross-Architecture Differential Fuzzer**: Design a lightweight ROC Arcade bytecode/fixed-point fuzzer modeled on PPSSPP `2.0`'s CPU backend fuzzer (`#22551`–`#22558`) to guarantee zero PC-vs-Android-vs-Wasm rollback desyncs.
2. **Android Audio & Dual-Screen TV Mode**: Evaluate Oboe (AAudio) + device-change callbacks and external-display TV mode (game on HDMI/cast, touch/gamepad overlay on phone) for `id-android`.
3. **Background-Thread Save States**: Measure snapshot copy-on-write vs. background-thread compression latency so ROC Arcade rewind/rollback never drops a 60 Hz frame.
4. **GPU Regression Matrix**: Define a CI check across low-end and mid/high-range mobile Vulkan drivers to catch shader/sampling regressions like PPSSPP `2.0`'s centroid-sampling bug before release.

## Cross-Links

- **Parent `r2` Deep Dive**: [PPSSPP (`1.19`–`2.0.2`, 2025–2026)](./ppsspp-119-to-202-2025-2026-xmb-lle-ir-jit-sdl3-metal-oboe-android-17-and-ad-hoc-relay-2026.md)
- **Related Lane 1 Note**: [SDL3 3.4 (2026): SDL_GPU API, App Callbacks & Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
