---
slug: bevy-wit-wasmtime-modding-sandbox
title: "Sandboxed Game Modding & Plugins with WIT + wasmtime (Bevy Ecosystem Pattern)"
category: games-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - bevy-016-to-018-ecs-relationships-gpu-driven-rendering-2026.md
  - wasm4-and-firefly-zero-wasm-fantasy-consoles-2026.md
  - wasm4-roc-cartridge-abi-prototype.md
  - ../crosscutting/latency-ladder.md
---

# Sandboxed Game Modding & Plugins with `WIT` + `wasmtime` (Bevy Ecosystem Pattern)

## Executive Summary

The **`WIT` (WebAssembly Interface Types) + `wasmtime` Component Model** modding pattern—demonstrated in the Bevy `0.16` ecosystem by _Settletopia_ (March 2025, Rust mods compiled to Wasm components)—replaces unsafe native `.so`/`.dll` plugins and dynamically typed Lua bridges with **capability-based, statically typed, memory-isolated Wasm components**. Using `wasmtime::component::bindgen!`, a Rust host generates zero-boilerplate typed traits from a `.wit` world definition while isolating untrusted community mods behind linear-memory bounds (`ResourceLimiter`), wall-clock **epoch-based interruption** (`Engine::increment_epoch` + `Store::set_epoch_deadline`), and optional deterministic **instruction fuel** (`Config::consume_fuel`). For `60 Hz` game loops (16.67 ms total frame budget), the decisive architectural rule is **coarse-grained batched hooks** (passing snapshots or command buffers once per tick/event) rather than chatty per-entity FFI crossings, paired with **epoch interruption** (up to 2–3x faster than fuel instrumentation per `wasmtime` docs) and strict `ResourceLimiter` memory caps so bulk instructions like `memory.copy` cannot stall a frame.

## Architecture, History & Evolution

1. **Legacy Game Modding Trade-Offs**: Traditional PC/arcade modding fell into two extremes: native C/Rust dynamic libraries (fast, zero-copy, but total process-compromise and ABI fragility across compiler versions) or embedded scripting VMs like Lua/Rhai/Python (safe and hot-reloadable, but dynamically typed, GC-jitter prone, and single-language).
2. **Core Wasm vs. Component Model (`WIT`)**: Early Wasm plugin hosts required manual linear-memory pointer/length marshaling, custom JSON/CBOR serialization, and ad-hoc host function registries. The WebAssembly **Component Model** and **`WIT`** standardize high-level value types (records, variants, lists, strings, flags) and opaque handle-backed **resources** (`Resource<T>`, `ResourceAny`, `ResourceTable`) via the Canonical ABI.
3. **Bevy Ecosystem Adoption (`2025–2026`)**: Highlighted in _This Week in Bevy_ (March 24, 2025), _Settletopia_ showcased compiling Rust mods to Wasm components against a `WIT` world hosted inside Bevy via `wasmtime`. Because `wasmtime::component::bindgen!` ingests a `wit/` directory (including `wit/deps/` packages) and emits strongly typed Rust host traits and pre-instantiated component handles (`*Pre`), Bevy systems can hold `Store<ModState>` resources and invoke typed mod exports cleanly without unsafe FFI glue.
4. **Async & Streaming Extensions**: Newer `wasmtime::component` APIs (`component-model-async` with `Accessor`, `StreamAny`, `FutureProducer`) enable non-blocking host I/O so blocking calls inside a mod suspend a Rust `Future` rather than freezing the host thread.

## Mechanics, Isolation Model & Resource Metering

### `WIT` World & `bindgen!` Execution Boundary

- **Host-Side Generation**: `wasmtime::component::bindgen!({ world: "arcade-mod", path: "wit" })` generates:
  - Rust traits for every imported host interface (`add_to_linker`), ensuring a mod can **only** call explicitly granted game capabilities (no ambient filesystem, network, or clock access unless WASI interfaces are wired in).
  - Typed export wrappers and pre-instantiated `*Pre` descriptors so instantiating or resetting a mod avoids repeated linking overhead.
  - Explicit resource tables (`ResourceTable`) mapping guest-visible opaque handles (`Resource<T>` / `ResourceAny`) to host ECS entities or asset handles, with explicit drop semantics.
- **Canonical ABI Cost at `60 Hz`**: Every host↔guest call across the Component Model lifts/lowers composite types (`list<T>`, `string`, nested records) across linear memory boundaries. Calling a mod **once per tick** with a flat `list<u8>` or compact command buffer keeps overhead minimal; calling a mod **1,000 times per frame** per entity multiplies boundary-crossing and allocation overhead.

### Fuel vs. Epoch Interruption & `ResourceLimiter`

| Control Mechanism                                            | Enforcement Model                                                                       | Relative Execution Overhead                                      | Primary Strength                                                                    | Known Bypass / Failure Mode                                                                      |
| ------------------------------------------------------------ | --------------------------------------------------------------------------------------- | ---------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| **Epoch Interruption** (`Config::epoch_interruption`)        | Global `Engine::increment_epoch` ticker checked at function prologues & loop back-edges | Low (up to **2–3x faster** than fuel in `wasmtime` measurements) | Enforces real wall-clock budgets per frame; traps or yields cleanly                 | Does not interrupt blocking host calls; `memory.copy` checks epoch only at instruction start     |
| **Instruction Fuel** (`Config::consume_fuel`)                | Synchronous instruction counter decremented inside compiled Wasm                        | Higher (noticeable slowdown vs. epochs)                          | **Deterministic** CPU budget (identical fuel for identical inputs—ideal for replay) | Synchronous only; cannot preempt blocking host functions or wall-clock sleep loops               |
| **`ResourceLimiter`** (`Store::limiter`)                     | Caps linear memory growth, table elements, and instance counts                          | Negligible (checked on growth/instantiation)                     | Prevents OOM and bounds max `memory.copy` duration                                  | Must be explicitly configured per `Store`; default Wasm64/large linear memory allows huge copies |
| **Async Host Timeout** (`tokio::time::timeout` + async WASI) | Cancels suspended Rust `Future` on host-side I/O wait                                   | Low (async state machine)                                        | Prevents indefinite stalls inside host calls like `wasi:io/poll`                    | Requires async `Store` setup and careful cancellation safety                                     |

### Hardened `60 Hz` Mod-Loop Pattern

1. **Pre-compile & Cache Modules**: Compile `.wasm` components once at load time (or ahead-of-time via `Engine::precompile_component`) so frame loops never invoke Cranelift JIT compilation.
2. **Combine Epoch + `ResourceLimiter` (+ Optional Fuel for Deterministic Replays)**:
   - Run a lightweight epoch ticker (e.g., 1–2 ms tick resolution) and set `Store::set_epoch_deadline` to a tight per-frame budget (e.g., 2–4 ms) using `Store::epoch_deadline_trap` (or `epoch_deadline_async_yield_and_update` for background AI/mapgen mods).
   - Attach a `ResourceLimiter` capping each mod's linear memory (e.g., 16–64 MiB) so a single `memory.copy` cannot monopolize a frame.
   - If deterministic replay parity is required across machines, enable **fuel** with deterministic per-tick budgets and forbid non-deterministic host calls (wall clock, raw RNG).
3. **Never Expose Blocking Host Calls on the Render Thread**: Keep all host imports pure in-memory queries/command-buffer appends; route any disk/network asset fetch through async host queues.

## Trade-Offs, Failure Modes & Benchmarks

### Key Failure Modes

1. **Unbounded `memory.copy` Preemption Gap**: As documented in `wasmtime::Config`, bulk memory instructions (`memory.copy`, `memory.fill`) only check the epoch deadline once at instruction start. Without a `ResourceLimiter` capping linear memory, a malicious guest could trigger a multi-gigabyte copy that blows past a 16.67 ms frame deadline unpreempted.
2. **Host-Call Blocking & Sleep Evasion**: Neither fuel nor epochs interrupt Wasm code currently blocked inside a synchronous host function. Any mod-callable host function that sleeps, locks a contended mutex, or performs synchronous I/O bypasses Wasmtime's preemption entirely.
3. **Entity-Per-Call FFI Amplification**: Exposing fine-grained `get_transform(entity)` / `set_transform(entity)` host calls inside a tight mod loop over thousands of entities causes severe frame drops due to repeated Canonical ABI transitions; batching state deltas into flat typed arrays or command queues is essential.
4. **Guest Resource Leaks (`ResourceAny`)**: Host- and guest-exported resources must be explicitly dropped; leaking handles across hot-reloads exhausts the host `ResourceTable`.

## Cross-Platform, Wasm & Android Implications

- **Desktop (Linux, macOS, Windows)**: `wasmtime` Cranelift JIT runs natively on `x86_64` and `AArch64` with full Component Model, epoch interruption, and `ResourceLimiter` support.
- **Browser (`wasm32-unknown-unknown` Host)**: **Critical Limitation** — `wasmtime` itself is a native JIT/AOT runtime and does **not** run inside a browser Wasm sandbox. A Bevy game targeting both native cabinets and web browsers must abstract its mod host behind a trait: `wasmtime` on native desktop/Android, and either browser-native `WebAssembly.instantiate` (`jco` / JS glue) or an embedded interpreter (`wasmi`) on the web target.
- **Android (`aarch64-linux-android`)**: `wasmtime` supports `AArch64` Linux/Android, though JIT executable-memory restrictions (`W^X` / SELinux policies on Android) favor **AOT-precompiled `.cwasm` artifacts** or `wasmi` for unsigned community mods loaded at runtime on mobile devices.

## Verification Status: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts (Primary Sources)**:
  - _Settletopia_ demonstrated Rust-to-Wasm modding in Bevy using `WIT` and `wasmtime` ([This Week in Bevy, Mar 24, 2025](https://thisweekinbevy.com/issue/2025-03-24-016-release-candidate-bevy-lint-02-and-more-game-demos)).
  - `wasmtime::component::bindgen!` generates typed Rust host traits, linker wiring, `*Pre` pre-instantiated handles, and `Resource<T>`/`ResourceAny`/`ResourceTable` abstractions from `.wit` worlds ([Wasmtime `bindgen!` Docs](https://docs.wasmtime.dev/api/wasmtime/component/macro.bindgen.html), [`wasmtime::component` Docs](https://docs.wasmtime.dev/api/wasmtime/component/index.html)).
  - `wasmtime::Config` explicitly documents that epoch-based interruption is up to **2–3x faster** than fuel-based interruption in some measurements, that neither epochs nor fuel preempt blocking host calls, and that bulk memory instructions like `memory.copy` only check epochs at instruction start—recommending `ResourceLimiter` to bound heap size ([Wasmtime `Config` Docs](https://docs.wasmtime.dev/api/wasmtime/struct.Config.html), [Interrupting Wasm Execution](https://docs.wasmtime.dev/examples-interrupting-wasm.html)).
- **Vendor / Community Guidance**:
  - Combining epoch interruption (wall-clock timeout) with fuel (deterministic CPU budget) and async host timeouts (`tokio::time::timeout`) is recommended against infinite loops, backtracking DoS, and sleep-based evasion ([Systems Hardening — Wasmtime Epoch Interruption, May 2026](https://www.systemshardening.com/articles/wasm/wasmtime-epoch-interruption-security/)).
- **Speculation / Open Local Verification**:
  - Exact microsecond per-call latency of `wasmtime` Component Model batched hooks at `60 Hz` inside `developing-today/code` (`ROC Arcade` host) has **not** been benchmarked locally yet.
  - Browser-side fallback performance (`jco` JS-component shim vs. `wasmi`) for running the same `.wit` mod on web `ROC Arcade` requires a dedicated prototype.

## Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`ROC Arcade` (`#28437`) & `Roc`**: `WIT` + `wasmtime` maps almost 1-to-1 onto `Roc`'s pure-application / capability-gated-platform architecture. Defining a canonical `roc-arcade.wit` world lets both `Roc`-compiled Wasm cartridges and third-party Rust/Zig/C mods execute under identical capability sandboxes, with deterministic fuel budgets guaranteeing replayable arcade runs.
- **`id` & `Launchpad`**: `Launchpad` can inspect a `.wit` world manifest before running community extensions or local tools, enforcing fail-closed capability grants (`ResourceLimiter` + epoch deadlines) without granting ambient filesystem or `id` key access.
- **`Super` & `Fleet`**: On homelab `Fleet` nodes supervised by `Super`, untrusted webhook/automation plugins can run as `wasmtime` components with strict epoch timeouts and zero OS-level container overhead.

## Primary Citations

1. [This Week in Bevy — `0.16` Release Candidate & _Settletopia_ `WIT`/`wasmtime` Modding (Mar 24, 2025)](https://thisweekinbevy.com/issue/2025-03-24-016-release-candidate-bevy-lint-02-and-more-game-demos)
2. [Wasmtime Docs — `wasmtime::Config` (Epoch vs. Fuel Interruption, `memory.copy` & `ResourceLimiter`)](https://docs.wasmtime.dev/api/wasmtime/struct.Config.html)
3. [Wasmtime Docs — Interrupting Wasm Execution](https://docs.wasmtime.dev/examples-interrupting-wasm.html)
4. [Wasmtime Docs — `wasmtime::component::bindgen!` Macro Reference](https://docs.wasmtime.dev/api/wasmtime/component/macro.bindgen.html)
5. [Wasmtime Docs — `wasmtime::component` Module & `ResourceTable`](https://docs.wasmtime.dev/api/wasmtime/component/index.html)
6. [Systems Hardening — Safe Module Termination with Wasmtime Epoch-Based Interruption (May 13, 2026)](https://www.systemshardening.com/articles/wasm/wasmtime-epoch-interruption-security/)
