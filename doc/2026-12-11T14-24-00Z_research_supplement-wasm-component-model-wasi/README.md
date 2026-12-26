# Research Supplement: WebAssembly Component Model, WASI Preview 2, and Guest Preemption (Track D: D25-D27)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track D (D25 WebAssembly Component Model and WIT interface typing, D26 WASI Preview 2 capability handles, D27 Wasmtime fuel and epoch preemption)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement evaluates the WebAssembly Component Model and WASI Preview 2 as a portable, capability-scoped host boundary for ID extensions and user-authored apps:

1. How does the Component Model's WIT (WebAssembly Interface Types) layer replace ad-hoc linear-memory FFI with language-neutral typed boundaries?
2. How does WASI Preview 2 structure OS interactions (`wasi:io`, `wasi:filesystem`, `wasi:http`) around explicit resource handles instead of ambient global authority?
3. How does Wasmtime bound CPU and memory consumption for untrusted guest components using fuel metering and epoch interruption?

## 2. Primary Source Findings

### 2.1 WebAssembly Component Model and WIT (D25)

Core WebAssembly modules expose only numeric types (`i32`, `i64`, `f32`, `f64`) and raw linear memory, forcing hosts and guests to agree on custom serialization conventions. The WebAssembly Component Model layers a canonical ABI and high-level type system on top of core modules (see [WebAssembly Component Model](https://component-model.bytecodealliance.org/)).

Interfaces and worlds are declared in WIT (WebAssembly Interface Types) (see [WIT Design Documentation](https://component-model.bytecodealliance.org/design/wit.html)):

- **Rich value types**: Strings, lists, records, variants, results, options, and owned/borrowed resource handles cross component boundaries through a standardized Canonical ABI.
- **Shared-nothing composition**: Components do not share linear memory; data is copied or passed via opaque resource handles across the boundary, isolating guest bugs and memory corruption.
- **Worlds as capability contracts**: A `world` explicitly lists every `import` a guest requires and every `export` it provides, making authority requirements inspectable statically before instantiation.

### 2.2 WASI Preview 2 Capability Handles (D26)

WASI (WebAssembly System Interface) defines modular, capability-based system interfaces expressed in WIT (see [WASI Overview](https://wasi.dev/) and [WebAssembly/WASI Repository](https://github.com/WebAssembly/WASI)).

Key properties of WASI Preview 2 (0.2):

- **No ambient authority**: A guest component cannot open arbitrary filesystem paths or sockets unless the host explicitly links a preopened directory descriptor or HTTP client capability into its world imports.
- **Resource handles and streams**: Files, network sockets, and pollables are represented as typed WIT resources whose lifetimes are managed cleanly by the host runtime.
- **Composable virtualizations**: Because every import is a typed interface, the host can substitute an in-memory virtual filesystem, a mock clock, or a rate-limited network proxy without modifying guest binaries.

### 2.3 Wasmtime Fuel Metering and Epoch Preemption (D27)

Running untrusted or user-authored components inside a shared host requires deterministic resource limits. Wasmtime provides two complementary execution-bounding mechanisms (see [Wasmtime Documentation](https://docs.wasmtime.dev/)):

- **Fuel metering**: Inserts instruction-cost accounting into compiled guest code; execution traps or yields deterministically once the configured fuel budget reaches zero. Useful for reproducible compute quotas.
- **Epoch interruption**: Maintains a shared atomic epoch counter incremented by a host watchdog thread; guest code checks the epoch at loop backedges and function entries with lower steady-state overhead than per-instruction fuel counting.
- **Memory and table limits**: Store-level `ResourceLimiter` hooks cap maximum linear memory growth and table sizes per guest instance.

## 3. Comparative Summary

| Mechanism           | Primary Role                | Overhead Profile              | Determinism          | Best Fit in ID                             |
| ------------------- | --------------------------- | ----------------------------- | -------------------- | ------------------------------------------ |
| WIT + Canonical ABI | Typed host/guest contract   | Copy at boundary (zero-share) | High                 | Plugin APIs, app platform worlds           |
| WASI 0.2 Handles    | Scoped I/O authority        | Handle lookup per call        | Host-controlled      | Virtualized storage, clocks, HTTP          |
| Wasmtime Fuel       | Instruction-count budgeting | Moderate (counter decrements) | Exact                | Deterministic tests, metered batch jobs    |
| Wasmtime Epochs     | Wall-clock preemption       | Low (periodic atomic check)   | Coarse (timer-based) | Interactive UI and server request timeouts |

## 4. Design Takeaways for ID

1. **Define ID platform surfaces as explicit WIT worlds**: Declaring each app tier's imports in WIT lets ID inspect and display required capabilities before running a guest package.
2. **Virtualize WASI imports for deterministic replay**: Injecting virtual clocks, deterministic PRNG streams, and scoped storage handles through WASI imports enables reproducible guest execution.
3. **Combine epoch preemption with memory limiters**: Use Wasmtime epoch interruption for low-overhead interactive timeouts, and pair it with fuel budgets when deterministic step limits are needed in tests.
4. **Keep boundaries coarse enough to amortize copying**: Because the Component Model enforces shared-nothing linear memory, design WIT APIs around batched structured payloads rather than per-element calls.

## 5. References

1. [WebAssembly Component Model](https://component-model.bytecodealliance.org/)
2. [WIT Design Documentation](https://component-model.bytecodealliance.org/design/wit.html)
3. [WASI Overview](https://wasi.dev/)
4. [WebAssembly/WASI Repository](https://github.com/WebAssembly/WASI)
5. [Wasmtime Documentation](https://docs.wasmtime.dev/)
   | Mechanism | Primary Role | Overhead Profile | Determinism | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | WIT + Canonical ABI | Typed host/guest contract | Copy at boundary (zero-share) | High | Plugin APIs, app platform worlds |
   | WASI 0.2 Handles | Scoped I/O authority | Handle lookup per call | Host-controlled | Virtualized storage, clocks, HTTP |
   | Wasmtime Fuel | Instruction-count budgeting | Moderate (counter decrements) | Exact | Deterministic tests, metered batch jobs |
   | Wasmtime Epochs | Wall-clock preemption | Low (periodic atomic check) | Coarse (timer-based) | Interactive UI and server request timeouts |
