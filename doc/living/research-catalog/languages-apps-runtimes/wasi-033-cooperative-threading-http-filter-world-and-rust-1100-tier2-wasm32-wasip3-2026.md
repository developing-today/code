# WASI 0.3.3 (Dec 2026): Component Model Cooperative Threading (`🧵`), Experimental `wasi:http/filter`, and Rust `1.100.0` Tier 2 `wasm32-wasip3`

- **Slug**: `wasi-033-cooperative-threading-http-filter-world-and-rust-1100-tier2-wasm32-wasip3-2026`
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Status**: Completed
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Related Issues**: `Refs #20785`
- **Related Catalog Articles**:
  - [WASI 0.3.0 to 0.3.1 Completion: Async Streams, HTTP Middleware Worlds & Map (2026)](./wasi-030-to-031-completion-async-streams-http-middleware-worlds-and-map-2026.md)
  - [Wasmtime 52 and Dec 2026 Security Wave: Pulley, `.cwasm`, Fuel & WASI 0.3](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md)
  - [`wit-bindgen` 0.51–0.64: WASIp3 Async Rust, Zig & Kotlin Component Bindings (2026)](./wit-bindgen-051-to-064-wasip3-async-rust-zig-and-kotlin-component-bindings-2026.md)
  - [Extism vs. Wasmtime WIT and Hyperlight-Wasm for `id`, `fleet`, and Roc Plugins (2026)](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)
  - [LLVM 22 to 23, ClangIR, BOLT, and Roc Zig Compiler (Late 2026)](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)

---

## Executive Summary

On **December 8, 2026**, the WebAssembly WASI Subgroup shipped **WASI 0.3.3** (`https://github.com/WebAssembly/WASI/releases`), the fourth release on the bi-monthly WASI 0.3 release train. It delivers two landmark capabilities for plugin hosts, edge runtimes, and polyglot toolchains:

1. **Component Model Cooperative Threading (`🧵`, `#971` / `#972`)**: Standardizes canonical built-ins allowing a single WebAssembly component instance to run multiple cooperative threads **without requiring core Wasm shared memory or atomics** (only one thread executes at a time per instance; parallel hardware thread spawning `🧵②` is explicitly deferred). While `🧵` introduces no WIT syntax changes, **runtimes and toolchains must implement the `🧵` built-ins to claim WASI 0.3.3+ compliance**. Backed by `wasi-libc#799`'s `pthread_*` shim, this unlocks `std::thread` in Rust, goroutines in Go, and Python threading inside single-threaded Wasm sandboxes.
2. **Experimental `wasi:http/filter` World**: Shipped behind an unstable release flag alongside `wasi:http/service` and `wasi:http/middleware`, targeting resource-constrained HTTP hosts (edge proxies, embedded gateways, and lightweight Workers-class isolates).

In parallel, **Rust `1.100.0`** promoted **`wasm32-wasip3` to Tier 2** (`rust-lang/rust#161940`), gated on **LLVM 23** and **`wasi-sdk-34+`** (`WASI_SDK_PATH`), while accepting **`wasm32-none-component`** (`no_std` components, `rust#162615`) and **`wasm32-webp2`** (`rust#163487`) as Tier 3 targets. For `developing-today/code`, this establishes a clear 2027 migration path for `id`, `fleet`, `super`, and Roc-host Wasm plugins—while flagging three concrete adoption gates (`wasi-sdk-34` in Nix, runtime `🧵` support, and host-enforced isolation).

---

## 1. History & The Bi-Monthly WASI 0.3 Release Train

Following the one-off WASI Subgroup ratification vote for **WASI 0.3.0** (`2026-06-11`), which rebased WASI onto native Component Model `future<T>`, `stream<T>`, and `async func` primitives (retiring WASI 0.2's `wasi:io/poll` `pollable` machinery), the subgroup adopted a predictable bi-monthly release train on the second Tuesday of every even month (`https://github.com/WebAssembly/WASI/blob/main/docs/Release.md`):

| Release              | Date                           | Status / Highlights                                                                                                                               |
| -------------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| **WASI 0.3.0**       | `2026-06-11`                   | One-off vote; native Component Model async (`future<T>`, `stream<u8>`), unified socket `error-code`, `wasi:http/service` & `wasi:http/middleware` |
| **WASI 0.3.1**       | `2026-08-11`                   | Component Model `implements` and `map<K, V>` WIT expressivity                                                                                     |
| **WASI 0.3.2**       | `2026-10-13`                   | Bi-monthly point release (note: WASI roadmap page briefly lagged GitHub Releases as "Planned")                                                    |
| **WASI 0.3.3**       | `2026-12-08`                   | **Cooperative threading (`🧵`) required for 0.3.3+ compliance**; experimental `wasi:http/filter` world                                            |
| **WASI 0.3.4–0.3.6** | `2027-02-09`, `04-13`, `06-08` | Scheduled bi-monthly train releases                                                                                                               |

WASI `0.3` is now officially designated **Stable, current**, with `0.2` marked **Stable, superseded by 0.3** and `0.1` (`wasip1`) marked **Legacy**.

---

## 2. Architecture & Design Trade-Offs

### 2.1 Cooperative Threading (`🧵`) vs. Shared-Memory Threads (`🧵②`)

| Dimension                   | WASI 0.3.3 Cooperative Threading (`🧵`)                                                    | Parallel Hardware Threads (`🧵②`, Deferred)                                     |
| --------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------- |
| **Execution Model**         | Multiple cooperative threads inside one component instance; strictly one runs at a time    | True concurrent OS/hardware threads executing simultaneously                    |
| **Core Wasm Prerequisites** | **None** — works on standard linear memory without `shared-memory` or `atomics`            | Requires core Wasm threads, shared linear memory, and atomic instructions       |
| **WIT / Interface Impact**  | Zero WIT syntax changes; exposed via Component Model canonical built-ins                   | Requires cross-thread synchronization/sharing semantics                         |
| **Language Unlocks**        | `pthread_*` in `wasi-libc` (`#799`) -> Rust `std::thread`, Go goroutines, Python threading | CPU-bound multi-core parallelism inside a single guest                          |
| **Host Determinism & Fuel** | Preserves deterministic single-threaded fuel accounting and simpler sandboxing             | Complex scheduling, non-deterministic interleavings, Spectre/timing mitigations |

**Key Trade-Off**: Cooperative threading (`🧵`) solves the _API compatibility_ problem (letting unmodified Rust/Python/Go libraries that call `std::thread` or `pthread_create` run inside a Wasm Component without rewriting them to `async`/Futures) while avoiding the _security and runtime complexity_ of shared-memory atomics. It does **not** accelerate CPU-bound compute across multiple cores—compute parallelism still belongs to host-managed multi-instance pools (or native Rust/Zig/OpenBLAS libraries outside Wasm).

### 2.2 `wasi:http/filter` vs. `service` and `middleware`

WASI 0.3.0 split HTTP into `wasi:http/service` (leaf handlers) and `wasi:http/middleware` (composable request/response wrappers). WASI 0.3.3 introduces **`wasi:http/filter`** behind an unstable flag specifically for **resource-constrained hosts** (reverse proxies, Envoy/edge filters, and tight-memory isolates) that need lightweight request/response inspection and mutation without carrying the full general-purpose service/middleware world footprint.

### 2.3 Rust `wasm32-wasip3` Tier 2 Toolchain Stack

Verified from `https://doc.rust-lang.org/beta/rustc/platform-support/wasm32-wasip3.html` and `https://github.com/rust-lang/goals/issues/656`:

- **Tier & Version**: Promoted to **Tier 2** in **Rust `1.100.0`** (`rust-lang/rust#161940`), maintained by `@alexcrichton` and `@yoshuawuyts`.
- **Hard Toolchain Floor**: Requires **LLVM 23**, **`wasi-sdk-34` or later** (`WASI_SDK_PATH`), and LLVM's **`wasm-ld`** driver (LLD).
- **Conditional Compilation**: `#[cfg(all(target_os = "wasi", target_env = "p3"))]`.
- **Companion Rust Targets**: `wasm32-none-component` (`rust#162615`, `no_std` components without `wasi-libc` bloat) and `wasm32-webp2` (`rust#163487`, browser-oriented Component Model target) both advanced to Tier 3 in late 2026.

---

## 3. Failure Modes, Security Boundaries & Compatibility Traps

1. **Silent Runtime Incompatibility at `0.3.3`**: Because `🧵` has no WIT syntax, a component compiled against WASI `0.3.3` with `wasi-libc` cooperative threads will look identical at the WIT level to a `0.3.2` component, yet **will fail to instantiate** on any Wasmtime/Jco/edge runtime that has not implemented the `🧵` canonical built-ins.
2. **Cooperative Starvation (Yield-Loop DoS)**: Because only one cooperative thread runs at a time inside an instance, a guest thread spinning in a tight CPU loop without yielding starves sibling cooperative threads (and blocks async I/O progress) unless the host enforces **Wasmtime fuel or epoch interruption** at the instance level.
3. **Rust `std::thread` Lag Behind Spec**: While WASI `0.3.3` standardized `🧵` on Dec 8, 2026, the `rustc` book explicitly warns that `wasm32-wasip3` is **not yet tested in Rust CI** and `std::thread::spawn` continues to return an error until `wasi-libc#799` integration lands in Rust's `std` (targeted for Rust `1.101+` / early 2027).
4. **Host Isolation Is Never Automatic**: As documented in the November 20, 2026 WASI security boundary audit (`https://hidekazu-konishi.com/entry/webassembly_outside_the_browser.html`), WASI grants zero default host access, _but_ enforcing the capability boundary at the world level is 100% the host's responsibility (highlighted by Wasmtime's October 29, 2026 host permission-check advisory). Furthermore, Wasmtime's 24-month LTS (versions divisible by 12) does not freeze internal Rust APIs, and Docker Desktop Wasm support is deprecated.

---

## 4. Fact vs. Claim & Open Questions

- **Verified Facts**:
  - WASI `0.3.3` shipped `2026-12-08` with Component Model cooperative threading (`🧵`, `#971`/`#972`, single active thread, no shared memory/atomics, no `🧵②` parallel spawning, required for `0.3.3+` runtime compliance) and experimental `wasi:http/filter` (`https://github.com/WebAssembly/WASI/releases`).
  - Rust `wasm32-wasip3` reached Tier 2 in Rust `1.100.0`, requiring LLVM 23, `wasi-sdk-34+`, and `wasm-ld` (`https://github.com/rust-lang/goals/issues/656`, `https://doc.rust-lang.org/beta/rustc/platform-support/wasm32-wasip3.html`).
  - Third-party IDE tooling already tracks `0.3.3` (e.g., Whippy WIT Plugin `1.0.5` bundled WASI `0.3.3` on Dec 15, 2026).
- **Open Questions / Watchlist for Q1 2027**:
  - Exact stabilization timeline for `wasi:http/filter` (candidate for `0.3.4` on Feb 9, 2027 or `0.3.5` on Apr 13, 2027).
  - Jco (JavaScript/browser Component Model runtime) and Cloudflare Workers native adoption of `0.3.3` `🧵` built-ins.
  - When `std::thread` stops returning `Unsupported` on `wasm32-wasip3` in Rust stable + `nixpkgs` packaging of `wasi-sdk-34`.

---

## 5. Cross-Platform, Wasm, Android & Nix Implications

- **Android (`id` & `roc-arcade`)**: Because `🧵` requires **zero shared memory or atomics**, cooperative-threaded WASI `0.3.3` components run cleanly inside embedded Wasmtime/Pulley on Android without colliding with Android's 16 KiB page-size guard pages, `Cross-Origin-Opener-Policy`/`SharedArrayBuffer` restrictions in Android WebView, or OS thread-limit quotas.
- **Nix & Hermetic Builds**: Building `wasm32-wasip3` components in `developing-today/code` now has a concrete Nix pin tuple: **Rust `>= 1.100.0` + LLVM `23` + `wasi-sdk >= 34` + `wasm-ld`**. For ultra-small plugins (e.g., `id` policy filters or Roc arcade micro-plugins), track **`wasm32-none-component`** (`no_std`) to avoid pulling `wasi-libc` altogether.
- **Cloudflare Workers / Edge**: Cloudflare Workers continues to use its JS/V8 host ABI rather than native WASI `0.3.3` worlds; keep `wasi:http/filter` evaluated for our self-hosted `fleet` / `super` Rust edge gateways rather than assuming drop-in Cloudflare Workers support.

---

## 6. Concrete Relevance to `developing-today/code`

| Project / Surface                           | Decision / Action                                                                                        | Rationale                                                                                                                                                  |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`fleet` & `super` Plugin Hosts**          | **Target WASI `0.3.3` (`wasm32-wasip3`) for 2027; gate on Wasmtime `🧵` support + fuel/epoch caps**      | Eliminates `wasi:io/poll` boilerplate via native async and lets guest libraries use cooperative `std::thread` without exposing shared memory or atomics.   |
| **`id` Embedded / Android Plugins**         | **Prefer `wasm32-none-component` (`no_std`) for tiny pure logic; `wasm32-wasip3` for std-heavy plugins** | Avoids `wasi-libc` overhead where unnecessary while keeping Android WebView/16 KiB compatibility intact.                                                   |
| **Edge HTTP Filtering (`super` / `fleet`)** | **Track `wasi:http/filter` (experimental in `0.3.3`)**                                                   | Purpose-built for resource-constrained HTTP filter pipelines; wait for flag removal before stabilizing public plugin contracts.                            |
| **Nix CI / Build Flake**                    | **Pin `wasi-sdk-34` + LLVM 23 alongside Rust `1.100+` when enabling `wasm32-wasip3`**                    | Hard prerequisite documented in the `rustc` platform-support book; run local `wasmtime` UI tests since upstream Rust CI does not yet test `wasm32-wasip3`. |

---

## 7. Primary Sources

1. WebAssembly WASI Subgroup, _WASI Releases (`v0.3.0`–`v0.3.3`, Dec 8, 2026)_: https://github.com/WebAssembly/WASI/releases
2. WebAssembly WASI Subgroup, _Release Schedule & Release Train (`docs/Release.md`)_: https://github.com/WebAssembly/WASI/blob/main/docs/Release.md
3. WebAssembly WASI Issue #971, _Adopt Component Model cooperative threading (`🧵`) for WASI 0.3.3_ (2026-12-02): https://github.com/WebAssembly/WASI/issues/971
4. Rust Project Goals #656, _Wasm Components 2026 Tracking (`wasm32-wasip3` Tier 2 in Rust 1.100.0, `wasm32-none-component`, `wasm32-webp2`)_: https://github.com/rust-lang/goals/issues/656
5. The `rustc` Book, _Platform Support: `wasm32-wasip3` (Tier 2, LLVM 23, `wasi-sdk-34`)_: https://doc.rust-lang.org/beta/rustc/platform-support/wasm32-wasip3.html
6. Hidekazu Konishi, _WebAssembly Outside the Browser — What the Host Grants, Where It Runs, and Security Boundaries_ (2026-11-20): https://hidekazu-konishi.com/entry/webassembly_outside_the_browser.html
