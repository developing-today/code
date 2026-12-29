---
title: "Firefly Zero Zig SDK & Wasm Cartridge Host ABI for ROC Arcade"
lane: "games-and-engines"
batch: "lane1-b062"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
  - "#28437"
---

# Firefly Zero Zig SDK & Wasm Cartridge Host ABI for ROC Arcade

> **Status**: `r2` promoted research article (expanded from `r1` starter draft seeded by [Firefly Zero Multi-Language Wasm Cartridge ABI & Zig/Rust SDKs (2026)](./firefly-zero-zig-sdk-and-multi-language-wasm-cartridge-abi-2026.md) and [WASM-4-Inspired Memory-Mapped Cartridge ABI](./roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md)).

## Executive Assessment

**Firefly Zero** provides the cleanest production blueprint in 2026 for a deterministic, multi-language WebAssembly fantasy-console host ABI. All four primitives evaluated in the `r1` draft—**per-callback Wasm fuel limits**, **declarative `firefly.toml`-style manifests with `_bin` bring-your-own `.wasm` and SHA-256-verified `[files]`**, **deterministic RNG seeding (`set_seed` / `get_random`)**, and **live `cpu`/`memory`/`fuel` telemetry**—map directly onto the **ROC Arcade** cartridge specification and pair naturally with Roc's Zig-based compiler rewrite.

---

## 1. Verified Primary-Source Facts

### 1.1 Runtime & Multi-Language SDK Ecosystem

Per [Firefly Zero GitHub](https://github.com/firefly-zero) and [Firefly Zero Internal Projects](https://docs.fireflyzero.com/internal/projects/):

- **Core runtime stack**: `firefly-runtime` (Rust, using the `wasmi` WebAssembly interpreter for deterministic instruction-level fuel metering), `firefly-emulator` (desktop host), `firefly-main` (handheld hardware firmware), `firefly-hal`, and `firefly-cli` (`ff`).
- **Official guest SDKs**: `firefly-zig`, `firefly-rust`, `firefly-go`, `firefly-moon`, `firefly-c`, `firefly-odin`, `firefly-nelua`, and `firefly-as`. Rust `#![no_std]` guest cartridges use the `talc` allocator.
- **Packaging**: Exported ROM archives use ZIP with **ZSTD** compression (compression method `93`).

### 1.2 Declarative Manifest (`firefly.toml`) & Bring-Your-Own `.wasm`

Per [Firefly Zero Configuration (`firefly.toml`)](https://docs.fireflyzero.com/dev/config/):

- **Required identity fields**: `author_id`, `app_id`, `author_name`, and `app_name` (ASCII Latin identifiers).
- **Stack & compiler controls**: Optional `lang`, `compile_args`, and `stack_size` (default **`16384` bytes = 16 KiB**). For Zig projects, placing a custom `build.zig` in the project root overrides `ff build`'s default Zig build script.
- **Declarative `[cheats]` table**: Maps human-readable cheat names to integer command IDs (e.g., `set-health = 3`), invoked from the CLI via `ff runtime cheat set-health 100`, which calls the guest export `cheat(cmd: i32, val: i32) -> i32`.
- **Verified `[files]` asset pipeline**: Each entry specifies `path`, optional `url` and `sha256` (validated on download), and `copy` boolean. By default (`copy = false`), `ff build` auto-converts PNG assets into Firefly's native palette-indexed image format using the declared `palette`.
- **Special asset keys**: `_bin` (with `copy = true` to bundle a precompiled `.wasm` binary and bypass `ff build` language compilation), `_splash`, and `_manual`.

### 1.3 Fuel Limits, Deterministic RNG, and Live Telemetry

Per [Firefly Zero Debugging](https://docs.fireflyzero.com/dev/debugging/) and [Firefly Zero Multiplayer](https://docs.fireflyzero.com/dev/net/):

- **Per-callback fuel traps**: `wasmi` enforces a fixed instruction fuel budget per host callback (`boot`, `update`, `render`); runaway loops terminate cleanly with `runtime error: error calling boot: all fuel consumed by WebAssembly` instead of freezing the host.
- **Deterministic RNG (`set_seed` / `get_random`)**: By default `get_random` is unpredictable and synchronized across multiplayer peers; calling `set_seed` locks the PRNG sequence for reproducible replay verification and automated regression tests.
- **Live `ff runtime monitor` telemetry**: Exposes three real-time panels:
  - `cpu`: `lag`, `busy`, and `idle` fractions per frame.
  - `memory`: `floor` (last non-zero byte in linear memory) and `ceil` (allocated 64 KiB Wasm pages).
  - `fuel`: `min`, `max`, `mean`, and `stdev` fuel consumed per `update` and `render` callback.
- **Inspection & debugging caveat**: `ff inspect` inspects ROM and Wasm sections, but upstream `wasmi` (`wasmi#538`) does not yet emit WebAssembly stack tracebacks on traps; authors bisect traps using `log_debug` and `wasm2wat`.

---

## 2. Vendor & Upstream Claims vs. Unverified Benchmarks

- **Upstream / ecosystem benchmarks (`wasmi` vs. `wasmtime` fuel)**:
  - `wasmi` provides deterministic, zero-JIT-compile-pause interpreter fuel metering suited to small fantasy-console cartridges and embedded targets.
  - `wasmtime` JIT fuel metering adds ~5% overhead in Polkadot FRAME benchmarks (higher in tight inner loops with frequent branches), whereas `wasmtime` epoch interruption avoids per-instruction overhead at the cost of coarse wall-clock (non-deterministic) preemption.
- **Unverified / Speculative**: Exact 60 FPS fuel budgets and frame-time headroom for Roc-compiled Wasm cartridges running on `wasmi` vs. `wasmtime` have **not** been benchmarked in `developing-today/code`. Roc's reference-counting / arena patterns in Wasm may consume more instructions per frame than hand-tuned Zig, which could shift the crossover point between `wasmi` and `wasmtime`.

---

## 3. Answering Open Design Questions

### 3.1 `wasmi` vs. `wasmtime` Fuel Metering for 60 FPS ROC Arcade Cartridges

| Dimension                        | `wasmi` (Interpreter + Fuel)      | `wasmtime` (Cranelift JIT + Fuel) | `wasmtime` (JIT + Epoch Interruption) |
| -------------------------------- | --------------------------------- | --------------------------------- | ------------------------------------- |
| Determinism across CPUs          | Exact instruction count           | Exact instruction count           | Wall-clock (non-deterministic)        |
| Startup / cartridge swap latency | Near-instant (no JIT compile)     | Tens of ms per module             | Tens of ms per module                 |
| Tight-loop throughput            | 5x–20x slower than JIT            | Near-native (~5%+ fuel overhead)  | Near-native (~0–1% overhead)          |
| Embedded / Web host portability  | Runs in `no_std` and Wasm-in-Wasm | Native x86_64/ARM64 only          | Native x86_64/ARM64 only              |

**Recommendation (Speculation / Architecture)**: Adopt a **two-tier host execution policy** behind a single ROC Arcade runtime trait:

1. Default desktop/CI verification & deterministic replay runner to **`wasmi` with strict per-callback fuel limits** (matching Firefly Zero's guarantee that a cartridge passes deterministic fuel and replay checks identically on Linux, macOS, Windows, and Wasm-in-browser).
2. Allow an optional **`wasmtime` JIT + fuel** backend on desktop hosts for heavier 3D/software-rasterizer cartridges that exceed `wasmi`'s 16.6 ms frame budget, keeping identical fuel accounting semantics when testing determinism.

### 3.2 `firefly-zig` `build.zig` Ergonomics vs. Roc's Zig Compiler Wasm Output

- Firefly Zero's `_bin` (`copy = true`) escape hatch solves the multi-compiler problem cleanly: ROC Arcade's cartridge packager (`arcade.toml`) should never hardcode a single guest compiler invocation. Instead, treat Roc's Zig-compiled `.wasm` output as a first-class `_bin` input alongside optional `build.zig` hooks for Zig/C host shims.
- Adopt Firefly's `stack_size = 16384` (16 KiB) default with explicit manifest override, and mirror `[cheats]` (`cheat(cmd: i32, val: i32) -> i32`) as a **dev/QA-only deterministic test hook** (disabled in leaderboard/verified replay mode) so automated tests can jump directly to boss states or edge-case levels.

---

## 4. Concrete Relevance to Platform Architecture

- **Roc & ROC Arcade**: Define `arcade.toml` with Firefly-inspired `stack_size`, SHA-256-verified `[files]` asset conversion, `_bin` precompiled `.wasm` support (for Roc's Zig compiler output), and `set_seed`/`get_random` deterministic RNG. Surface `cpu` (`lag`/`busy`/`idle`), `memory` (`floor`/`ceil`), and per-callback `fuel` (`min`/`max`/`mean`/`stdev`) in the host diagnostics overlay.
- **`id`**: Cartridge manifests and SHA-256 `[files]` digests align cleanly with `id`'s content-addressed artifact model—allowing signed cartridge bundles to be stored and synced as immutable blobs.
- **Launchpad**: Use ZSTD-compressed ROM bundles + deterministic `wasmi` fuel/replay smoke tests in Launchpad CI gates to validate all 298 ROC Arcade cartridges without GPU drivers.
- **Super & Fleet**: Deterministic `set_seed` + per-callback fuel limits enable safe, sandboxed execution of untrusted community cartridges on Fleet edge/preview workers without risking CPU starvation.
