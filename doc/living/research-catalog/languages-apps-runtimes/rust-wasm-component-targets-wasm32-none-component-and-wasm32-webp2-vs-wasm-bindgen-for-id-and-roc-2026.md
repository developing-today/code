# Rust Tier 3 WebAssembly Component Targets (`wasm32-none-component` & `wasm32-webp2`) vs. `wasm-bindgen` for `id` and `roc-arcade` (2026)

- **Status:** Active Reference (Dec 2026)
- **Lane:** Research Library Lane 3 — Languages, Apps & Runtimes
- **Primary Sources:**
  - The `rustc` Book — [`wasm32-none-component` Platform Support](https://doc.rust-lang.org/nightly/rustc/platform-support/wasm32-none-component.html) (`rust-lang/rust#162615`, accepted via `compiler-team#948`)
  - Rust Compiler Team MCP — [`wasm32-webp2` Target Proposal (`compiler-team#1037`)](https://github.com/rust-lang/compiler-team/issues/1037) (proposed Sept 11, 2026; seconded Sept 19, 2026; accepted Sept 29, 2026; tracked in `rust-lang/rust#163487`)
  - Rust Project Goal — [2026 WebAssembly Components Roadmap (`rust-lang/goals#656`)](https://github.com/rust-lang/goals/issues/656)

## Executive Summary

By late 2026, Rust's WebAssembly Component Model strategy has crystallized into a three-target architecture tracked under [`rust-lang/goals#656`](https://github.com/rust-lang/goals/issues/656):

1. **`wasm32-wasip3`** (Tier 2 in Rust 1.100.0): Full `std` + WASI 0.3 async/cooperative threading for server, CLI, and cloud-edge workloads.
2. **`wasm32-none-component`** (Tier 3, implemented in `rust-lang/rust#162615`): Strictly `no_std` Component Model target with zero host API assumptions—ideal for lean custom SDKs and deterministic sandboxed guest modules.
3. **`wasm32-webp2`** (Tier 3, accepted in `compiler-team#1037` / tracked in `rust-lang/rust#163487`): Full `std` browser-specialized Component target backed by `web.wit`/`browser.wit` and `wasi-libc`—positioning Rust for native browser components alongside or eventually beyond `wasm-bindgen`.

For `developing-today/code`, the near-term architectural takeaway is split cleanly by host environment:

- **`roc-arcade` deterministic game cartridges & host-defined plugin sandboxes:** `wasm32-none-component` is the cleanest Rust target for custom WIT-defined worlds (no ambient WASI imports, minimal binary footprint, explicit allocator/panic hooks), pairing directly with `wit-bindgen` and `wasmtime` / `Pulley`.
- **`id` browser UI & client-side web bundles:** Keep `wasm32-unknown-unknown` + `wasm-bindgen` in production through 2027. `wasm32-webp2` requires `-Zbuild-std`, targets an early Firefox tech preview (`web.wit`), leaves Chrome/Safari native component execution unresolved without JS shims, and stubs `std::fs`, `std::net`, and `std::thread`.

---

## The 2026 Rust WebAssembly Component Target Triad

| Target Triple                         | Tier (Late 2026)                              | `std` Support                     | Host World / ABI                                | Primary Role                                                                   | Key Caveat                                                                                                    |
| :------------------------------------ | :-------------------------------------------- | :-------------------------------- | :---------------------------------------------- | :----------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------ |
| `wasm32-wasip3`                       | Tier 2 (Rust 1.100.0+)                        | Full `std`                        | WASI 0.3 (`0.3.3`/`0.3.4`)                      | Cloud, CLI, server & edge components with async streams/futures                | Heavy host surface if you only need a minimal custom ABI                                                      |
| `wasm32-none-component`               | Tier 3 (`rust#162615`)                        | `no_std` only                     | None (100% opt-in via `wit-bindgen`)            | Minimal custom SDKs, deterministic game cartridges, new-target testing         | Must supply `#[global_allocator]` & `#[panic_handler]`; `cfg` does not uniquely separate from `wasm32v1-none` |
| `wasm32-webp2`                        | Tier 3 (`compiler-team#1037` / `rust#163487`) | Full `std` (partial stubs)        | Browser `web.wit` / `browser.wit` + `wasi-libc` | Browser-native WebAssembly Components with working `std::time` / `std::random` | Needs `-Zbuild-std`; early Firefox tech preview; `std::fs`, `std::net`, `std::thread` return errors           |
| `wasm32-unknown-unknown` _(baseline)_ | Tier 2                                        | Partial `std` (panics on time/OS) | Core Wasm module + `wasm-bindgen`               | Production browser apps across Chrome, Firefox, Safari                         | `std` cannot depend on `wasm-bindgen`, causing runtime panics in third-party crates                           |

---

## Deep Dive 1: `wasm32-none-component`

Documented in [The `rustc` Book (`wasm32-none-component`)](https://doc.rust-lang.org/nightly/rustc/platform-support/wasm32-none-component.html) and maintained by `@alexcrichton`, `wasm32-none-component` fills the gap between bare core modules (`wasm32-unknown-unknown`, `wasm32v1-none`) and full WASI targets (`wasm32-wasip2`, `wasm32-wasip3`).

### Semantics & Toolchain Requirements

- **Component Output Without WASI Baggage:** Emits a **WebAssembly Component** (not a core module) with zero default environment or host API assumptions. All host imports and guest exports are strictly opt-in via WIT and `wit-bindgen`.
- **Mandatory `no_std` Hooks:** Because there is no default OS or WASI runtime, guest crates must provide their own `#[global_allocator]` (e.g., `dlmalloc` or `talc` over linear memory) and `#[panic_handler]`.
- **Zero Extra Linker Dependencies:** Cross-compiled using only the base LLVM toolchain and `wasm-component-ld` (built on LLD from the Rust source tree and shipped by default with compiler builds).
- **Default Wasm Features:** Inherits the same default WebAssembly feature set as `wasm32-unknown-unknown`.

### Critical Conditional Compilation Pitfall

The `rustc` Book recommends `#[cfg(all(target_family = "wasm", target_os = "none"))]` for bare-metal Wasm targets, **but explicitly warns that this predicate does not uniquely distinguish `wasm32-none-component` from `wasm32v1-none`**.

When a crate must emit component-specific WIT glue or disable core-module-only shims exclusively on `wasm32-none-component`, inspect the `TARGET` environment variable inside `build.rs` and emit a custom `rustc-cfg` flag (registered via `cargo::rustc-check-cfg`).

### Why This Matters for `roc-arcade` and `id` Plugin Sandboxes

- **Zero Ambient Authority:** In `roc-arcade` or sandboxed `id` extensions, accidental WASI imports (`wasi:filesystem`, `wasi:clocks`, `wasi:cli`) break strict determinism or force host runtimes to wire dummy adapters. `wasm32-none-component` guarantees the compiled `.wasm` component imports **only** the exact WIT interfaces declared by our host world (e.g., frame tick, controller input bitmask, audio ring buffer, framebuffer handle).
- **Leaner Footprint:** Eliminating `std` + WASI adapter scaffolding reduces binary size before `wasm-opt` (`binaryen`) passes and simplifies AOT precompilation (`.cwasm`) and fuel metering in `wasmtime`.

---

## Deep Dive 2: `wasm32-webp2` (`compiler-team#1037`)

Proposed on September 11, 2026 by `@alexcrichton`, seconded on September 19, 2026 by `@Mark-Simulacrum`, and accepted on September 29, 2026 (`major-change-accepted`, tracked in `rust-lang/rust#163487`), [`compiler-team#1037`](https://github.com/rust-lang/compiler-team/issues/1037) introduces a browser-specialized Tier 3 Component target.

### Target Configuration & `web.wit` Architecture

- **Target Attributes:** `target_os = "web"`, `target_env = "p2"` (emits a WebAssembly Component modeled like `wasm32-wasip2`, intentionally excluding WASI 0.3 async features initially).
- **Browser Specialization (Not Generic JS):** Explicitly scoped to the **web browser platform**, not WASI and not non-browser JS runtimes.
- **Joint `web.wit` / `browser.wit` Effort:** Backed by a formalized `web.wit` / `browser.wit` interface co-developed by the Bytecode Alliance and Mozilla SpiderMonkey/Firefox, targeting a late-2026 Firefox browser tech preview.
- **`std` Implementation Strategy:**
  - Uses `wasi-libc` / `wasi-sdk` compiled for `wasm32-webp2` to translate POSIX-style calls (such as `clock_gettime`) onto `web.wit`.
  - Sources cryptographic/PRNG randomness directly from `web.wit`.
  - Unimplementable browser POSIX APIs (`std::fs`, `std::net`, CLI arguments) return standard runtime `io::Error` / unsupported errors rather than panicking unexpectedly.
  - `std::thread` initially returns an error; future ABI evolution is reserved for `wasm32-wasip3`-style cooperative threading (explaining the `"p2"` preview/no-async suffix).
  - Long-term bindings path: a `wit-bindgen`-generated `web.wit` crate analogous to `web-sys`, where early Firefox measurements indicate potential binding-call speedups over `web-sys` JS glue.

### The `wasm-bindgen` vs. `wasm32-webp2` Debate

The MCP discussion in [`compiler-team#1037`](https://github.com/rust-lang/compiler-team/issues/1037) surfaced a core architectural fault line that directly affects our browser roadmap:

- **The `wasm-bindgen` Critique (`@syrusakbary`):** Argued that `wasm-bindgen` already supports browser capabilities—including Web Worker threads and JSPI coroutines—questioned diverging Rust target triples from upstream LLVM target semantics, and objected to omitting `"component"` from the `wasm32-webp2` triple name.
- **The `std` Ecosystem Counterargument (`@kpreid`):** Pointed out that `wasm-bindgen` **cannot** make `std::time::Instant` or future `std::random` work transparently on `wasm32-unknown-unknown` because `std` cannot depend on `wasm-bindgen`. As a result, unmodified third-party crates silently compile and then panic at runtime in browsers (noting Externally Implementable Items as an alternative mechanism).
- _(Process note: `@oli-obk` locked `#1037` on Sept 17, 2026 as off-topic to keep deep technical debate on Zulip per compiler-team MCP procedure.)_

---

## Failure Modes & Adoption Risks

1. **Multi-Browser Compatibility Gap (`wasm32-webp2`):** Native `web.wit` execution is initially focused on a Firefox tech preview. Shipping `wasm32-webp2` to Chrome and Safari users requires transpilation/shimming (e.g., `jco`), which reintroduces JS glue overhead and negates the early Firefox binding-speed advantage.
2. **Nightly `-Zbuild-std` Churn:** Both `wasm32-none-component` and `wasm32-webp2` are Tier 3 targets without prebuilt `rustup` standard libraries, requiring nightly toolchains and `-Zbuild-std` (or `core`/`alloc` builds) in CI.
3. **Silent `cfg` Misrouting on `wasm32-none-component`:** Relying on `target_os = "none"` conflates `wasm32v1-none` (core module) with `wasm32-none-component` (component). Always gate component-only code via a `build.rs` check on `TARGET`.
4. **Stubbed Concurrency & I/O on `wasm32-webp2`:** Crates assuming `std::thread::spawn` or `std::net::TcpStream` will compile cleanly on `wasm32-webp2` and fail at runtime with errors—an improvement over panics, but still requiring explicit WebSocket/WebRTC/WebWorker abstractions for `id`.

---

## Concrete Recommendations for `developing-today/code`

1. **Prototype `wasm32-none-component` for `roc-arcade` Rust Guest Cartridges (2027 Q1):**
   - Define a minimal `roc-arcade:cartridge` WIT world (init, tick, input, audio/video buffer) and compile a reference Rust guest with `wasm32-none-component` + `wit-bindgen` + `talc` allocator.
   - Measure stripped component size (before/after `wasm-opt`) and `wasmtime` fuel/Pulley startup latency against `wasm32-wasip2` and `wasm32-wasip3`.
2. **Keep `id` Web Frontend on `wasm32-unknown-unknown` + `wasm-bindgen`:**
   - Do not migrate production `id` browser bundles to `wasm32-webp2` until (a) `rust#163487` lands with a stable `web.wit` schema, (b) `wasm32-webp2` reaches Tier 2 or has reproducible Nix/Cargo `-Zbuild-std` caching, and (c) cross-browser fallback performance in Chromium and WebKit is benchmarked against `wasm-bindgen`.
3. **Prepare Shared Crates for Target Hygiene Now:**
   - Audit `id` shared crates for `std::time::Instant` and `#[cfg(target_arch = "wasm32")]` assumptions so they cleanly separate core-module browser shims from component targets (`wasm32-wasip3`, `wasm32-none-component`, `wasm32-webp2`) via `build.rs` `TARGET` checks.

---

## Related Research Catalog Entries

- [WASI 0.3.3 Cooperative Threading, `http-filter` World & Rust 1.100 Tier 2 `wasm32-wasip3` (2026)](./wasi-033-cooperative-threading-http-filter-world-and-rust-1100-tier2-wasm32-wasip3-2026.md)
- [Rust 1.101.0 (Dec 2026) Release Audit: Stabilizations, ABI, Cargo & Migration for `id`, `fleet` & `roc`](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
- [`wit-bindgen` 0.51 to 0.64: WASI P3 Async, Rust, Zig & Kotlin Component Bindings (2026)](./wit-bindgen-051-to-064-wasip3-async-rust-zig-and-kotlin-component-bindings-2026.md)
- [Wasmtime 52 & Dec 2026 Security Wave: Pulley, `.cwasm`, Fuel & WASI 0.3](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md)
- [Binaryen `wasm-opt` v125–v134a: Wasm 3.0 Stack Switching, Wide Arithmetic, FP16 SIMD & `wasm-split`](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
