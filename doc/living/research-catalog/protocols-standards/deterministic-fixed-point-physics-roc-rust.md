---
slug: deterministic-fixed-point-physics-roc-rust
title: "Bit-Exact Deterministic Fixed-Point Physics & Snapshot Serialization for Roc/Rust Rollback Netplay"
category: protocols-standards
lane: games-and-engines
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - ggrs-ggpo-rollback-netcode-wasm-determinism-2026.md
  - ggpo-ggrs-rollback-netcode-deterministic-arcade.md
  - webrtc-datachannel-ggrs-matchbox-browser-netplay.md
  - ../crosscutting/latency-ladder.md
---

# Bit-Exact Deterministic Fixed-Point Physics & Snapshot Serialization for Roc/Rust Rollback Netplay

## Executive Summary

Cross-architecture rollback netcode (`GGRS` / `GGPO`) across `x86_64`, `arm64` (Android & Apple Silicon), and `wasm32` requires **bit-exact simulation determinism** and **sub-millisecond state snapshotting**. Even a 1-ULP floating-point divergence in a trigonometric call, FMA contraction, NaN payload, or Wasm 3.0 Relaxed SIMD lane causes catastrophic state desyncs within seconds of rollback resimulation.

**Recommendation for ROC Arcade**: Mandate **integer fixed-point arithmetic (`I32` Q16.16 / `I64` Q32.32)** for all Roc gameplay simulation state and collision physics, prohibit platform `libm` trig and Wasm Relaxed SIMD in simulation modules, enforce canonical NaN + fixed-width 128-bit SIMD rules whenever Rust/Wasmtime hosts execute float helpers, pack mutable simulation state into a **fixed-layout POD snapshot strictly `< 16 KB`**, and verify lockstep convergence every N frames with **BLAKE3 state checksums**.

---

## Architecture, Arithmetic & Snapshot State Model

### Key Question 1: Cross-Arch Float vs. Fixed-Point (`libm` Drift, Rapier, & Wasm 3.0 Relaxed SIMD)

Why naive IEEE 754 floating-point fails across `x86_64`, `arm64`, and `wasm32`:

| Hazard Vector                                  | Root Cause                                                                                                                                                                 | Cross-Arch Impact                                                                  | Mitigation                                                                                                                                  |
| :--------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------ |
| **Platform `libm` Transcendentals**            | `f32::sin()`, `cos()`, `atan2()`, `powf()` delegate to OS `libm` (`glibc`, `musl`, Apple `libSystem`, Bionic) with 0.5–2 ULP implementation variance                       | Immediate divergence between Linux `x86_64`, Android `arm64`, and browser `wasm32` | Use integer fixed-point CORDIC/LUT trig in Roc, or pure-Rust `libm` / `nalgebra::ComplexField` in Rust                                      |
| **Wasm 3.0 Relaxed SIMD**                      | Wasm 3.0 Relaxed SIMD (`fma`, approx reciprocal/rsqrt, relaxed swizzle) intentionally permits hardware-dependent rounding (single vs. double rounding, x86 `RSQRTPS` LUTs) | Breaks cross-CPU rollback determinism in exchange for ~30% speedup                 | Disable `wasm_relaxed_simd` (or force deterministic profile); allow only fixed-width 128-bit Wasm SIMD (`v128`, 236 bit-exact instructions) |
| **NaN Bit-Pattern Non-Determinism**            | WebAssembly spec leaves quiet/signaling NaN payloads unspecified across CPUs                                                                                               | Breaks BLAKE3 raw-memory state hashing even when gameplay looks identical          | Eliminate floats from hashed state, or enable Wasmtime `cranelift_nan_canonicalization`                                                     |
| **SIMD Lane Width & Solver Order**             | Rapier `0.36` `enhanced-determinism` is **incompatible with `simd8`** (lane width forms its own determinism domain)                                                        | `x86_64` AVX2 (`simd8`) diverges from `arm64` NEON (`simd4`) and scalar `wasm32`   | Prefer integer fixed-point physics for arcade games; if using Rapier, disable `simd8` and enable `enhanced-determinism`                     |
| **Dynamic Memory / Non-Deterministic Imports** | `memory.grow` OOM depends on host RAM; epoch-based interrupts fire asynchronously                                                                                          | Divergent allocation failure or trap timing during rollback                        | Pre-allocate fixed max memory/tables; use fuel-based metering and disable `memory_init_cow` in Wasmtime                                     |

### Fixed-Point Arithmetic Design (`Q16.16` & `Q32.32` in Roc / Rust)

1. **Primary Coordinate & Velocity Representation (`I32` Q16.16)**:
   - Range: `[-32768.0, +32767.99998]` with `1 / 65536` (`~0.000015`) spatial resolution—ideal for 2D/2.5D arcade arenas (fighting, shmups, platformers, puzzle, sports).
   - Intermediate multiplications widen to `I64` (`(a_i64 * b_i64) >> 16`) before clamping/narrowing back to `I32`, preventing silent overflow without hardware FPU involvement.
2. **Deterministic Math Primitives**:
   - **Square Root**: Integer binary restoring/Newton-Raphson `isqrt(u64) -> u32`, bit-identical on every ISA.
   - **Trigonometry**: 1024-entry or 4096-entry static Q16.16 quarter-wave sine lookup table with linear interpolation, using integer brads (`0..65536` = `0..2π`) so angle wraparound is a single bitmask (`& 0xFFFF`).
   - **PRNG**: Explicit state-carried `Xoshiro128++` or `PCG32` stored inside the simulation snapshot—never `rand::thread_rng()` or wall-clock seeds.

### Key Question 2: Snapshot Size Budget (`< 16 KB` for 60 Hz 7-Frame Rollback)

At `60 Hz` (`16.67 ms` frame budget), a worst-case 7-frame rollback requires **1 state restore + up to 7 simulation ticks + 7 state saves** inside a single render interval (`~10–12 ms` CPU budget after rendering/audio).

| Budget Component                      | Target Limit                                       | Design Pattern                                                                                   |
| :------------------------------------ | :------------------------------------------------- | :----------------------------------------------------------------------------------------------- |
| **Total Mutable State Snapshot**      | **`< 16 KB`** (ideally `2–8 KB` for arcade titles) | Flat, fixed-capacity SoA/AoS struct; zero heap pointers (`Vec`/`HashMap` forbidden in sim state) |
| **Snapshot Save/Load Time**           | **`< 0.05 ms`** per frame                          | Contiguous `memcpy` / fixed-endian byte slice; no `serde_json` or reflection in hot loop         |
| **State Checksum (Desync Detection)** | **`< 0.02 ms`** per check                          | `BLAKE3` hash over canonical little-endian snapshot bytes exchanged every 15–30 frames           |
| **Cold / Immutable Assets**           | **0 bytes in snapshot**                            | Tilemaps, sprite metadata, hitboxes, and audio banks live outside the rollback ring buffer       |
| **Ring Buffer Memory (8–16 frames)**  | **`128 KB – 256 KB`**                              | Fits comfortably inside L2 cache on desktop `x86_64`, Android `arm64`, and browser Wasm          |

---

## History & Evolution

- **GGPO (2006) → GGRS (Rust, 2021–2026)**: Tony Cannon's GGPO proved rollback netplay for 2D fighting games by keeping emulated arcade RAM snapshots tiny (`< 64 KB`). Rust's `GGRS` brought GGPO semantics to native Rust and `wasm32` WebRTC (`Matchbox`), exposing cross-architecture float drift when desktop and browser peers played together.
- **Rapier `enhanced-determinism` & Wasm 3.0 (2025–2026)**: Rapier `0.36` formalized strict IEEE 754-2008 + `nalgebra::ComplexField` determinism while explicitly excluding `simd8`. Simultaneously, Wasm 3.0 (September 2025) standardized **Relaxed SIMD** for ML/media throughput, creating a new determinism footgun for game engines that accidentally enable `-C target-feature=+relaxed-simd`.

---

## Trade-Offs, Failure Modes & Benchmarks

- **Fixed-Point vs. Deterministic Float (`Rapier enhanced-determinism`)**:
  - _Fixed-Point (`I32`/`I64`)_: 100% immune to FMA contraction, NaN payload drift, `libm` divergence, and Relaxed SIMD; trivially maps to Roc's `I32`/`I64` primitives without FFI marshaling. Trade-off: manual overflow discipline and bounded dynamic range.
  - _Deterministic Float (`Rapier`)_: Rich 3D rigid-body/joint solvers out of the box, but brittle under compiler flags (`-ffast-math`, FMA, `simd8`, Wasm Relaxed SIMD) and larger heap-backed physics worlds that are expensive to snapshot at 60 Hz.
- **Common Rollback Failure Modes**:
  1. **Hidden Mutable State Outside Snapshot**: Static counters, particle RNGs, or `HashMap` iteration order (randomized `SipHash` in Rust std) cause instant desyncs; always use `BTreeMap` or fixed-index arrays.
  2. **Presentation Coupled to Simulation**: Playing sound effects or spawning cosmetic particles inside `step()` causes audio stuttering during 7-frame rollbacks; emit deterministic event diffs only on confirmed frames or deduplicate by `(frame_id, event_id)`.
  3. **Padding Byte Leakage in BLAKE3 Hashing**: Raw `#[repr(C)]` struct transmutation can hash uninitialized struct padding bytes; serialize canonical little-endian fields explicitly or zero-initialize the entire snapshot arena.

---

## Cross-Platform, Wasm & Android Implications

- **Browser `wasm32` (`Matchbox` + WebRTC DataChannels)**: Compile with fixed-width 128-bit SIMD (`simd128`) only—never `+relaxed-simd`. Keep snapshots `< 16 KB` so JS/Wasm boundary copies (or Wasm linear memory ring buffers) never trigger GC pauses.
- **Wasmtime Native Host Sandboxing**: When running untrusted Roc/Wasm arcade cartridges inside Wasmtime, configure `cranelift_nan_canonicalization(true)`, `wasm_relaxed_simd(false)`, pre-allocated linear memory, `memory_init_cow(false)`, and deterministic fuel metering.
- **Android `arm64`**: Mobile thermal throttling makes 7-frame rollback spikes visible if `step()` exceeds `1.0 ms`. Fixed-point integer arithmetic and L2-resident `< 16 KB` snapshots keep rollback resimulation well inside mobile frame budgets.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Specifications & Documentation)

- Rapier `0.36`'s `enhanced-determinism` feature requires IEEE 754-2008 compliance, is incompatible with `simd8`, works with the `parallel` rayon solver, and requires pure-Rust `nalgebra::ComplexField` math rather than platform `f32::sin()`/`cos()` ([Rapier Determinism Guide](https://rapier.rs/docs/user_guides/rust/determinism)).
- Wasm 3.0 Relaxed SIMD intentionally introduces local hardware-dependent non-determinism (such as single vs. double rounding in FMA and x86 `RSQRTPS` approximation tables) ([WebAssembly 3.0 Release](https://webassembly.org/news/2025-09-17-wasm-3.0/), [WebAssembly Design Issue #1401](https://github.com/WebAssembly/design/issues/1401)), whereas fixed-width 128-bit Wasm SIMD (`v128`, 236 instructions) is bit-exact across architectures ([Wasm SIMD Reference](https://www.testmuai.com/learning-hub/wasm-simd-browser-support/)).
- Wasmtime's deterministic execution configuration requires deterministic host imports, `cranelift_nan_canonicalization`, disabling `wasm_relaxed_simd` (or forcing deterministic mode), pre-allocating max memory/tables, disabling `memory_init_cow`, and using fuel-based rather than epoch-based interruption ([Wasmtime Deterministic Execution](https://docs.wasmtime.dev/examples-deterministic-wasm-execution.html)).
- Nethercore's deterministic Wasm + GGRS pattern targets `< 16 KB` state snapshots for 60 Hz 7-frame rollback budgets with BLAKE3 state-hash desync verification ([Nethercore GGRS Pattern](https://mcpmarket.com/es/tools/skills/nethercore-game-development)).

### Vendor Claims

- WebAssembly Relaxed SIMD proposals cite up to ~30% throughput gains on SIMD-heavy workloads by allowing hardware-native approximation instructions ([WebAssembly Design Issue #1401](https://github.com/WebAssembly/design/issues/1401)).

### Speculation & Open Engineering Questions

- **Roc Compiler Codegen Guarantees**: As Roc's Zig-based compiler backend matures across `x86_64`, `arm64`, and `wasm32`, CI should run a cross-arch golden replay test suite (executing 10,000 fixed-point physics ticks on Linux `x86_64`, macOS/Android `arm64`, and `wasm32`, asserting identical BLAKE3 hashes) to catch any backend lowering regressions automatically.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Roc (ROC Arcade Program)**: Establishes the mandatory physics and serialization contract for all multiplayer ROC Arcade games: pure `I32`/`I64` Q16.16 simulation modules, zero `F32`/`F64` in rollback state, `< 16 KB` flat snapshots, and BLAKE3 checksums.
- **Launchpad**: Can host a deterministic cross-arch replay verifier in CI that runs identical input logs against native `x86_64` and `wasm32` builds and fails PRs on any BLAKE3 state-hash mismatch.
- **`id` & Super**: Enables peer-to-peer multiplayer arcade sessions over `id`'s Iroh/WebRTC transport with low-overhead spectator streaming (sending compact input logs + periodic `< 16 KB` keyframes rather than raw video).
- **Fleet**: Lightweight headless Fleet relay/referee nodes can verify competitive tournament replays by executing the deterministic Wasmtime profile (`cranelift_nan_canonicalization`, no Relaxed SIMD, fuel-metered) without needing GPUs.

---

## Bidirectional Cross-Links

- [GGRS / GGPO Rollback Netcode & Wasm Determinism (2026)](ggrs-ggpo-rollback-netcode-wasm-determinism-2026.md)
- [GGPO / GGRS Rollback Netcode for Deterministic Arcade Games](ggpo-ggrs-rollback-netcode-deterministic-arcade.md)
- [WebRTC DataChannel, GGRS & Matchbox Browser Netplay](webrtc-datachannel-ggrs-matchbox-browser-netplay.md)
- [Cross-Cutting Latency Ladder](../crosscutting/latency-ladder.md)

## Primary Citations

- [Rapier User Guide — Determinism (`0.36`, `enhanced-determinism`, `simd8` incompatibility)](https://rapier.rs/docs/user_guides/rust/determinism)
- [Wasmtime Documentation — Deterministic WebAssembly Execution](https://docs.wasmtime.dev/examples-deterministic-wasm-execution.html)
- [WebAssembly 3.0 Release Announcement (Sep 17, 2025)](https://webassembly.org/news/2025-09-17-wasm-3.0/)
- [WebAssembly Design Issue #1401 — Local Non-Determinism in Relaxed SIMD](https://github.com/WebAssembly/design/issues/1401)
- [TestMu AI — WebAssembly Fixed-Width 128-bit SIMD Browser Support](https://www.testmuai.com/learning-hub/wasm-simd-browser-support/)
- [Nethercore — Deterministic WASM Games with GGRS Rollback Netcode](https://mcpmarket.com/es/tools/skills/nethercore-game-development)
