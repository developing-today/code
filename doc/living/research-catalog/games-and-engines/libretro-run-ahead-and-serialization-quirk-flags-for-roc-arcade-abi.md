---
slug: libretro-run-ahead-and-serialization-quirk-flags-for-roc-arcade-abi
title: "Adopting libretro Serialization-Quirk Capability Flags & Optional Run-Ahead Latency Compensation in ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md
---

# Adopting `libretro` Serialization-Quirk Capability Flags & Optional Run-Ahead Latency Compensation in `ROC Arcade`

- **Status**: `r2` (promoted from `r1` starter draft on `2026-12-27`)
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [`libretro` & RetroArch Core ABI (`retro_serialize`, Serialization Quirks, Run-Ahead Latency & Arcade Frontend Patterns)](libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)

## Executive Summary

Across a 298-game **ROC Arcade** catalog (`#28437`) running sandboxed Wasm cartridges on desktop, web, and Android handhelds, **rewind, rollback netcode, and Run-Ahead latency compensation** all live or die by one contract: whether a cartridge's state snapshot is **complete, deterministic, fixed-size, and fast enough to round-trip in RAM every frame**.

RetroArch's `libretro` ABI solved this empirically over a decade of heterogeneous emulator cores using two complementary mechanisms:

1. **Explicit Serialization-Quirk Capability Flags (`RETRO_SERIALIZATION_QUIRK_*`)**: Instead of assuming every core's `retro_serialize` / `retro_unserialize` is safe for hot-loop rollback or disk persistence, `libretro.h` lets cores declare exact limitations (such as `RETRO_SERIALIZATION_QUIRK_INCOMPLETE (1 << 0)` and `RETRO_SERIALIZATION_QUIRK_MUST_INITIALIZE (1 << 1)`), allowing the frontend to gate rewind, netplay, and Run-Ahead safely without silent corruption.
2. **Single-Instance vs. Two-Instance Run-Ahead**: Introduced by Dwedit in RetroArch (2018), Run-Ahead eliminates **internal game-logic input lag** (e.g., 1 frame in NES _Super Mario Bros._, 2 frames in SNES _Super Mario World_) by speculatively advancing `N` frames in RAM on each tick—orthogonally to GPU sync or frame delay. **Two-Instance Mode** keeps audio cleanly decoupled on the primary instance while the secondary instance absorbs fast state loads and video-only lookahead.

For **ROC Arcade**, adopting an explicit **cartridge serialization capability bitmask** in `app.toml` / the Wasm ABI and implementing **optional 1-frame Run-Ahead** (gated by capability flags and a strict per-frame Wasm CPU budget) gives deterministic Roc cartridges crisp arcade responsiveness without breaking stateful or heavy games on low-power ARM handhelds.

## Architecture, Mechanics & State Model

### `libretro` Serialization Quirks -> ROC Arcade Capability Bitmask (Closing `r1` Question 1)

In `libretro.h`, cores advertise snapshot constraints via `RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS`, including `RETRO_SERIALIZATION_QUIRK_INCOMPLETE (1 << 0)` (save state omits parts of machine state—unsafe for deterministic netplay/Run-Ahead) and `RETRO_SERIALIZATION_QUIRK_MUST_INITIALIZE (1 << 1)` (core must initialize at least once before `retro_unserialize` succeeds), alongside size-variability, single-session, and audio/video side-effect caveats.

Because **ROC Arcade cartridges are pure functional Roc programs** whose state lives in an explicit linear-memory buffer (rather than sprawling C globals and opaque hardware pointers), ROC Arcade can invert `libretro`'s quirk list into a **positive capability bitmask** (`u32`) declared in both the cartridge manifest (`app.toml`) and the Wasm ABI handshake (`roc_arcade_capabilities() -> u32`):

| Bit      | ROC Arcade Capability Flag | Contract & Host Gating Rule                                                                                                                                                            |
| :------- | :------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `1 << 0` | `DETERMINISTIC_STATE`      | Identical `(state_bytes, input_frame)` always yields identical next state and framebuffer; required for rollback netplay, golden-frame CI, and Run-Ahead                               |
| `1 << 1` | `FIXED_SNAPSHOT_SIZE`      | `roc_state_size()` is constant across the entire session (no dynamic heap growth in serialized state); enables zero-allocation pre-allocated RAM ring buffers for rewind and Run-Ahead |
| `1 << 2` | `SUPPORTS_RUN_AHEAD`       | Cartridge supports headless fast-step (`roc_step(state, input, render_flags=SKIP_AV)`) with zero audio/video side effects and sub-budget state copy; required for host Run-Ahead       |
| `1 << 3` | `PURE_AUDIO_SEPARABLE`     | Audio synthesis can run on a primary instance while visual lookahead runs on a secondary state buffer (enables Two-Instance Run-Ahead without audio pops)                              |
| `1 << 4` | `PERSISTENT_SAVE_COMPAT`   | Snapshot format is versioned and endian-neutral for cross-session disk/cloud saves (distinct from volatile single-session RAM snapshots)                                               |

### Run-Ahead Mechanics: Single-Instance vs. Two-Instance Mode

Per RetroArch's official Run-Ahead documentation (Dwedit's specification):

- **Single-Instance Mode**:
  1. Disable audio and video callbacks; run `1` frame; **save state to RAM**.
  2. Run `N - 1` additional frames with audio and video disabled (when `N > 1`).
  3. Re-enable audio and video; run the final display frame.
  4. **Load state from RAM** to return the core to frame `t + 1` for the next tick.
- **Two-Instance Mode** (recommended by RetroArch whenever supported):
  1. **Primary instance** runs `1` frame with **audio only**, then saves state to RAM.
  2. **Secondary instance** loads that RAM state, runs `N - 1` frames discarding audio and video, then runs the display frame with **video only**.
- **Why ROC Arcade Has a Structural Advantage**: In C/C++ emulators, Two-Instance Mode requires duplicating an entire shared library (`dlopen` isolation) to avoid colliding global statics. In a **Wasmtime / Wasmi ROC Arcade host**, instantiating two isolated Wasm `Store`s—or even simpler, passing two disjoint immutable state buffers into a single stateless Wasm `roc_step(state_ptr, input, flags)` export—achieves Two-Instance isolation with **zero global-state collision** and minimal memory overhead.

## Trade-Offs, Failure Modes & Frame-Budget Ceilings

### Failure Modes

1. **Over-Configuring `N` Beyond Internal Game Lag**: RetroArch docs warn that setting Run-Ahead frames `N` higher than a game's true internal input latency causes **visible rollback/stutter** whenever buttons are pressed (the game jumps forward past frames that hadn't reacted yet). Because most native ROC Arcade games are written directly for the host with **0–1 frames** of internal logic lag (unlike legacy consoles with 1–2 frames of hardware/engine buffering), ROC Arcade should default Run-Ahead to **`0` (off)** and cap optional Run-Ahead at **`1` frame** unless a cartridge explicitly declares `internal_lag_frames >= 2`.
2. **Audio Glitches in Single-Instance Mode**: Rewinding audio DSP state every tick in Single-Instance Mode produces crackles when a cartridge mutates audio phase inside the same step function; Two-Instance separation (or decoupling audio playback in `Kira`/host mixer from visual step) avoids this entirely.
3. **Wasm Snapshot Bandwidth Overhead**: Serializing a multi-megabyte Wasm linear memory every frame destroys cache locality. Cartridges targeting `SUPPORTS_RUN_AHEAD` should export a compact, contiguous **simulation state slice** (typically `4 KB`–`256 KB` for 2D arcade games) rather than snapshotting the entire Wasm linear memory or framebuffer.

### Frame-Budget Ceiling on Low-Power ARM Handhelds (Closing `r1` Question 2)

At `60 Hz`, the entire frame budget is **`16.67 ms`** (leaving roughly `8–12 ms` for CPU simulation after GPU submission and OS compositor overhead).

- **Cost Model for `N`-Frame Run-Ahead**: Each display tick executes **`N + 1` simulation steps** (with A/V disabled on the first `N` steps) plus `1` RAM state save and `1` RAM state load. For **`N = 1`**, CPU simulation cost is roughly **`2x` baseline** (minus skipped pixel-rasterization work if the cartridge honors `SKIP_AV`).
- **Interpreter (`Wasmi`) vs. JIT/AOT (`Wasmtime`) on ARM Handhelds**:
  - **Verified Ecosystem Context**: Libretro's own testing confirmed NES/SNES/Genesis/GBA Run-Ahead runs at full speed on a Raspberry Pi 4 (quad-core Cortex-A72), whereas heavy cores (like Beetle PSX dynarec) require software rendering at 1x resolution plus Two-Instance Mode to stay within frame budget.
  - **Analytical Budget Rule for ROC Arcade**: Under an interpreter (`Wasmi`), pure simulation steps are significantly slower than native/JIT (`Wasmtime` AOT/Cranelift). Therefore, the ROC Arcade host should enforce an **adaptive frame-budget guard**: only activate `N = 1` Run-Ahead when the cartridge's rolling 95th-percentile headless step time (`t_step_no_av`) plus RAM snapshot copy satisfies **`2 * t_step_no_av + t_render + t_snapshot <= 10.0 ms`** (at `60 Hz`). If a low-power ARM handheld running `Wasmi` breaches `10.0 ms` for 3 consecutive frames, the host automatically disengages Run-Ahead and logs a telemetry fallback rather than dropping below `60 FPS`.

## Cross-Platform, Wasm & Android Implications

- **Web / Browser (`id` Wasm Host)**: Browser `requestAnimationFrame` + compositor chains often add `1–2` frames of display latency. Having `SUPPORTS_RUN_AHEAD` + `SKIP_AV` lets desktop browsers with fast JS/Wasm JIT engines reclaim `16.67 ms` cleanly on cartridges with 1 frame of internal lag.
- **Android Handhelds (`Launchpad`)**: Prefer `Wasmtime` AOT-compiled native code (or native Rust/Roc builds) over interpreted `Wasmi` on ARMv8 handhelds whenever Run-Ahead is enabled, and pair with `Sync to Exact Content Framerate` to prevent audio/video micro-stutter.

## Epistemic Boundaries

- **Verified Facts**:
  - `libretro.h` defines `RETRO_SERIALIZATION_QUIRK_INCOMPLETE (1 << 0)` and `RETRO_SERIALIZATION_QUIRK_MUST_INITIALIZE (1 << 1)` under the serialization-quirks contract.
  - RetroArch's official Run-Ahead documentation (Dwedit) defines the exact Single-Instance and Two-Instance algorithms, confirms all Run-Ahead save/load states stay strictly in RAM (never disk), confirms Run-Ahead targets internal game logic lag orthogonally to Hard GPU Sync / Frame Delay, and documents visual rollback/stutter if `N` exceeds a game's actual internal lag.
  - Libretro's published Run-Ahead posts report full-speed 8/16-bit Run-Ahead on Raspberry Pi 4 and note NES _Super Mario Bros._ (1 frame) and SNES _Super Mario World_ (2 frames) as canonical internal-lag examples.
- **Vendor & Author Claims**:
  - Performance benefits of Two-Instance Mode on ARM/Android handhelds and Switch ports are documented by Libretro authors and community setup guides.
- **Speculation & Open Questions**:
  - Exact millisecond timings for a 1-frame Run-Ahead step inside **`Wasmi` vs. `Wasmtime`** on target ARM handhelds (e.g., Anbernic/Retroid class SoCs) have **not** yet been benchmarked on real ROC Arcade `.wasm` cartridges; the `10.0 ms` adaptive guard is an analytical ceiling to validate once the `#28437` Wasm ABI benchmark harness lands.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Roc` (ROC Arcade Wasm ABI `#28437`)**: Add `roc_arcade_capabilities() -> u32` (`DETERMINISTIC_STATE`, `FIXED_SNAPSHOT_SIZE`, `SUPPORTS_RUN_AHEAD`, `PURE_AUDIO_SEPARABLE`, `PERSISTENT_SAVE_COMPAT`) and a `render_flags` parameter (`SKIP_AV`) to the cartridge step ABI, and require compact state slices rather than full-memory dumps.
- **`id` (Web Arcade & Rewind/Netplay)**: Gate browser rewind, deterministic replay sharing, and optional 1-frame Run-Ahead strictly on the cartridge capability bitmask so non-deterministic or heavy cartridges never corrupt state or stutter.
- **`Launchpad` (Android Handheld Host)**: Implement the `10.0 ms` rolling p95 adaptive Run-Ahead guard and prefer `Wasmtime` AOT over `Wasmi` on ARM handhelds to keep `60 Hz` pacing locked.
- **`Super` & `Fleet` (CI Golden-Frame & Benchmark Harness)**: Use `DETERMINISTIC_STATE | FIXED_SNAPSHOT_SIZE` in `Fleet` CI to run automated headless determinism and `Wasmi`/`Wasmtime` step-budget regression tests across all 298 ROC Arcade cartridges, surfacing per-cartridge p95 step timings in `Super`.

## Primary Citations

- [GitHub — `libretro/RetroArch` `libretro.h` (Serialization Quirks & Core ABI)](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h)
- [GitHub — `libretro/libretro-common` `libretro.h` (`RETRO_SERIALIZATION_QUIRK_*` Constants)](https://github.com/libretro/libretro-common/blob/master/include/libretro.h)
- [Libretro Docs — RetroArch Run-Ahead Guide (Single-Instance & Two-Instance Mechanics)](https://docs.libretro.com/guides/runahead/)
- [Libretro Blog — Runahead Archive (Internal Lag Frames, ARM/RPi4 & Dynarec Trade-Offs)](https://www.libretro.com/index.php/category/runahead/)
