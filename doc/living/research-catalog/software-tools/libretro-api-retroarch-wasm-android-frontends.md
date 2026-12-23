# libretro Core API & RetroArch Wasm/Android Frontends: Savestates & Run-Ahead

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Overview

The **libretro API** is a lightweight, **MIT-licensed** C99/C++ specification (`libretro.h`) that decouples portable game/emulator **cores** from platform-specific **frontends** (most notably the **GPLv3-licensed** reference frontend **RetroArch**) ([Libretro Development Overview](https://docs.libretro.com/development/libretro-overview/)). By standardizing frame stepping, RetroPad input abstraction, and bounded-size savestate serialization, libretro enables one core implementation to target desktop, Android, WebAssembly (Emscripten), and embedded Linux distributions while unlocking frontend-level **Rewind**, **Run-Ahead**, and **Rollback Netplay**.

## Verified API Contract & Mechanics

### 1. Core Lifecycle & Callback ABI

Cores compile into a single dynamically loadable library (`.so`/`.dll`/`.dylib`, or statically linked for Wasm/consoles) exporting a minimal C symbol surface ([Core Development Overview](https://docs.libretro.com/development/cores/developing-cores/)):

- **ABI Handshake**: `retro_api_version()` returns `RETRO_API_VERSION` so frontends reject incompatible struct/symbol layouts.
- **Callback Registration (`retro_set_*`)**: The frontend injects function pointers for video refresh, audio sample/batch output, input polling/state (via the unified **RetroPad** digital/analog abstraction plus keyboard, mouse, pointer, and lightgun), and `retro_environment_t` (an extensible command/query dispatch returning `bool` so new capabilities never break the C ABI).
- **Frame Loop**: `retro_init()` → `retro_load_game()` → repeated single-frame `retro_run()` calls on the main thread (calling libretro API callbacks from worker threads is strongly discouraged) → `retro_unload_game()` → `retro_deinit()`.

### 2. Savestate Serialization Invariant (`retro_serialize_*`)

Frontend features like rewind, run-ahead, and rollback netplay depend on a strict contract between `retro_load_game()` and `retro_unload_game()` ([Core Development Overview](https://docs.libretro.com/development/cores/developing-cores/)):

- `retro_serialize_size()` returns `0` if unsupported; otherwise the frontend queries it before calling `retro_serialize()` / `retro_unserialize()` (both returning `bool`).
- **Monotonic Non-Increasing Size Rule**: `retro_serialize_size()` may stay constant or **decrease** during a game session, **never increase**. This allows frontends to pre-allocate fixed-size RAM ring buffers once right after `retro_load_game()` without dynamic reallocation pauses during frame-accurate rewind or rollback.

### 3. Run-Ahead Latency Reduction

RetroArch's **Run-Ahead** feature eliminates _internal_ game-logic input lag (distinct from display/GPU lag addressed by Hard GPU Sync or Frame Delay) by speculatively advancing frames in RAM ([RetroArch Run Ahead](https://docs.libretro.com/guides/runahead/)):

- **Single-Instance Mode**: Disable A/V → run 1 frame → save state to RAM → run `N-1` extra frames with A/V disabled → enable A/V and render the visible frame → restore RAM savestate.
- **Two-Instance Mode**: Primary core executes audio-only and saves state; a secondary core loads that state, steps `N` frames ahead discarding A/V, and renders the video-only frame. Two-Instance mode works around cores with imperfect savestate cleanup at higher CPU/memory cost.
- **Failure Mode**: Setting Run-Ahead frames higher than a game's true internal lag causes visible stutter/rollback artifacts on button presses, and heavy cores on mobile/Wasm CPUs can drop below 60 Hz frame budgets.

## Cross-Platform Wasm & Android Implications

- **WebAssembly / Browser**: Because libretro cores avoid platform audio/video/windowing dependencies, C/C++/Rust/Zig cores compile cleanly to Wasm (Emscripten or custom Wasm hosts) with the frontend supplying WebGL/WebGPU and WebAudio Worklet callbacks.
- **Android**: RetroArch and custom Android libretro frontends load ARM64 `.so` cores via JNI and pair them with OpenGL ES or Vulkan video drivers ([Libretro](https://www.libretro.com/)). Strict `retro_serialize_size()` upper bounds are critical on mobile devices to avoid thermal throttling and GC/allocator stalls.
- **Licensing Separation**: Because `libretro.h` is **MIT-licensed**, clean-room custom frontends (e.g., a Roc/Rust or web host for `#28437`) can implement the libretro ABI without inheriting RetroArch's GPLv3 license ([Libretro Development Overview](https://docs.libretro.com/development/libretro-overview/)).

## Related Catalog Entries

- [WASM-4 & TIC-80 Fantasy Console Architectures](../software-tools/wasm4-tic80-fantasy-console-architectures.md)
- [GGPO & GGRS Rollback Netcode](../protocols-standards/ggpo-ggrs-rollback-netcode-deterministic-arcade.md)
- [MAME CHD v5 & RVZ Arcade Disc Compression (Starter Draft)](../software-tools/chd-rvz-arcade-disc-compression-preservation.md)
- [Latency Ladder](../crosscutting/latency-ladder.md)

## Sources

- [Libretro Docs — Development Overview](https://docs.libretro.com/development/libretro-overview/)
- [Libretro Docs — Core Development Overview](https://docs.libretro.com/development/cores/developing-cores/)
- [Libretro Docs — RetroArch Run Ahead](https://docs.libretro.com/guides/runahead/)
- [Libretro Official Site](https://www.libretro.com/)
