# `wazero` v1.9.0–v1.12.0 (2025–2026): Pure-Go `cgo`-Free Wasm Runtime, `golang.org/x/sys` Shift, Wasm 3.0 Progress, and `wasilibs/go-re2` → `wasm2go` Trade-Offs vs. Wasmtime for Fleet & Launchpad

- **Catalog lane**: Languages, Apps & Runtimes (`research-library-lane3`)
- **Batch**: `research-library-lane3-b151-v1`
- **Researched**: 2026-12-28
- **Tracking references**: `Refs #20785`
- **Status**: Living research catalog entry (2025–2026 verified baseline; current release: **`v1.12.0`**, May 28–29, 2026)

## Executive Summary

**`wazero`** ([tetratelabs/wazero](https://github.com/tetratelabs/wazero/releases)) is the dominant pure-Go WebAssembly runtime, designed to execute untrusted or polyglot Wasm modules inside Go binaries **without `cgo`**, avoiding C/C++ dynamic linking, glibc/musl ABI drift, and cross-compilation friction. Between February 2025 (`v1.9.0`) and May 2026 (`v1.12.0`), `wazero` matured its ARM64/WASI compiler backend, added compiled-module reference counting (`v1.10.0`), relaxed its historical zero-dependency rule by adopting a single `go.mod` dependency (`golang.org/x/sys` in `v1.11.0`), and advanced toward **Wasm 3.0** (`v1.12.0`).

At the same time, a high-signal ecosystem shift occurred in July–September 2026: **`wasilibs/go-re2`**—one of the flagship real-world libraries wrapping C++ via Wasm in Go—switched its default backend from `wazero` to **`wasm2go`** (ahead-of-time Wasm-to-Go transpilation) in July 2026 and **retired `wazero` support completely** on September 24, 2026 ([wasilibs/go-re2 Releases](https://github.com/wasilibs/go-re2/releases)).

For **`developing-today/code`** (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`, and Nix builds), this defines a sharp runtime selection boundary:

1. **Dynamic plugins in Go control planes → `wazero v1.12.0+`**: When a Go binary (e.g., an infrastructure controller, webhook, or CLI plugin host) must load **user-supplied or dynamically updated `.wasm` modules at runtime** without `cgo`, `wazero` eliminates shared-library (`ld.so` / `libwasmtime.so`) packaging pain and produces ~2 MB static cross-compiled binaries.
2. **Static C/C++ library wrapping in Go → AOT transpilation (`wasm2go`) or native Rust/Go**: When the Wasm payload is fixed at build time (like `go-re2`), AOT Wasm-to-Go compilation avoids JIT virtual-address-space reservations, `vm.memory_overcommit` failures, and 32-bit interpreter fallbacks.
3. **Rust hosts (`id`, `Fleet`, `Roc`) → Wasmtime 48 LTS / Extism / Hyperlight-Wasm**: Rust services should stay on Wasmtime/Cranelift (or Hyperlight-Wasm for double-sandboxed multi-tenant execution) rather than introducing a Go runtime boundary.

## 1. Architecture & 2025–2026 Release Evolution (`v1.8.0` → `v1.12.0`)

`wazero` embeds both a **native optimizing compiler** (emitting `amd64` and `arm64` machine code directly from Go without LLVM or C toolchains) and a **portable interpreter** (fallback for 32-bit or unsupported architectures), plus a capability-scoped WASI Preview 1 implementation (`sysfs`).

| Release                   | Date            | Key Capabilities, Fixes & Policy Shifts                                                                                                                                                                                                                                                               | Primary Source                                                                                                              |
| :------------------------ | :-------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------- |
| **`v1.8.0` / `v1.8.1`**   | Late 2024       | Raised Go floor to `1.21` (`-2` from latest Go release policy); faster Wasm compilation without runtime regression (`#2182`); Windows syscall and `sysfs` fd-reopen fixes                                                                                                                             | [GitHub Releases](https://github.com/tetratelabs/wazero/releases)                                                           |
| **`v1.9.0`**              | Feb 18, 2025    | Go `1.24` compatibility and compiler/runtime bug fixes (`#2378`, `#2365`)                                                                                                                                                                                                                             | [GitHub Releases](https://github.com/tetratelabs/wazero/releases)                                                           |
| **`v1.10.0` / `v1.10.1`** | Nov 9–11, 2025  | Added **reference counting for compiled modules** (`#2427`), ARM64 relocation-island fix for imported functions (`#2387`), fixed `getisar0` `SIGILL` on older Linux ARM64 kernels (`#2439`), WASI fixes (`#2412`, `#2415`); `v1.10.1` fixed a release-tag issue flagged by `sum.golang.org` (`#2444`) | [GitHub Releases](https://github.com/tetratelabs/wazero/releases), [Anitya](https://release-monitoring.org/project/376064/) |
| **`v1.11.0`**             | Dec 19, 2025    | Deliberately ended strict zero-dependency status by adding **one** `go.mod` dependency: `golang.org/x/sys` (improving OS/syscall maintenance across Linux/macOS/Windows)                                                                                                                              | [GitHub Releases](https://github.com/tetratelabs/wazero/releases)                                                           |
| **`v1.12.0`**             | May 28–29, 2026 | Advances toward **Wasm 3.0** (`#2426`); ships ~1.92–2.20 MB compressed cross-platform binaries (`linux`/`darwin`/`windows`, `amd64`/`arm64`)                                                                                                                                                          | [GitHub Releases](https://github.com/tetratelabs/wazero/releases)                                                           |

## 2. Failure Modes, Memory Constraints & the `go-re2` → `wasm2go` Inflection

Real-world production usage of `wazero` inside `wasilibs/go-re2` surfaced three concrete operational constraints that apply directly to constrained containers and homelab/edge nodes ([wasilibs/go-re2 Releases](https://github.com/wasilibs/go-re2/releases)):

| Failure Mode / Trade-Off                                          | Technical Root Cause                                                                                                                                                      | Operational Mitigation                                                                                                                                      |
| :---------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Strict `vm.memory_overcommit` & low-RAM (~1 GB) load failures** | Wasm 32-bit linear-memory guard regions reserve large virtual address spaces; hosts with strict overcommit policies or ~1 GB total memory can fail module initialization. | Use bounded linear-memory limits, test under container `RLIMIT_AS` / strict overcommit, or prefer AOT transpilation (`wasm2go`) for static C/C++ libraries. |
| **32-bit host fallback to interpreter**                           | `wazero`'s native compiler targets 64-bit `amd64`/`arm64`; on 32-bit systems it falls back to the Wasm interpreter, often running slower than Go's standard library.      | Restrict performance-sensitive `wazero` hosts to 64-bit Linux/macOS/Windows nodes.                                                                          |
| **ARM64 kernel / `SIGILL` edge cases**                            | Older Linux ARM64 kernels triggered `SIGILL` on `getisar0` CPU feature probing prior to `v1.10.0` (`#2439`).                                                              | Pin `wazero >= v1.12.0` for ARM64 Linux (Talos/NixOS/Raspberry Pi/Oracle ARM) deployments.                                                                  |
| **No Component Model / WASI Preview 2 parity with Wasmtime**      | `wazero` focuses on core Wasm (advancing toward Wasm 3.0) + WASI Preview 1 rather than full WIT Component Model isolation.                                                | Use **Wasmtime 48 LTS** or **Extism** when WIT interfaces, fuel metering, or Component Model composition are required.                                      |

## 3. Runtime & ABI Comparison: `wazero v1.12.0` vs. `wasm2go`, Wasmtime 48 LTS, and `cgo`

| Dimension                          | `wazero v1.12.0`                              | `wasm2go` (AOT Wasm→Go)                      | Wasmtime 48 LTS (Rust/C API)                         | Direct `cgo` / `.so` FFI                 |
| :--------------------------------- | :-------------------------------------------- | :------------------------------------------- | :--------------------------------------------------- | :--------------------------------------- |
| **Host Language & Linking**        | Pure Go (`cgo`-free, only `golang.org/x/sys`) | Pure Go (compiled into binary)               | Rust native (requires `cgo` + `libwasmtime` from Go) | C ABI (`ld.so`, glibc/musl coupling)     |
| **Dynamic Runtime Plugins**        | Yes (loads arbitrary `.wasm` at runtime)      | No (build-time static transpilation only)    | Yes (JIT/AOT + Component Model / WIT)                | Fragile (ABI drift, no memory sandbox)   |
| **Sandboxing & Capability Model**  | Wasm linear memory + explicit WASI `sysfs`    | Same Go process (no runtime plugin boundary) | Cranelift + fuel + epochs + WIT / Hyperlight option  | None (in-process UB crashes host)        |
| **Cross-Compilation & Nix Purity** | Trivial (`CGO_ENABLED=0` static binaries)     | Trivial (`CGO_ENABLED=0`)                    | Native in Rust/Nix; heavy C-API bridge in Go         | High friction across Linux/macOS/Android |

## 4. Cross-Platform, Wasm & Android Implications

- **Go services & CLIs**: `wazero v1.12.0` gives `CGO_ENABLED=0` static binaries across Linux, macOS, and Windows (`amd64`/`arm64`) with deterministic Nix packaging and zero `patchelf`/`ld.so` fixups.
- **Android (`id`) & Browser/Wasm**: `wazero` is a **host** runtime for Go, not a guest target for Android Kotlin/Rust (`UniFFI` / `Diplomat`) or browser Wasm. In `developing-today/code`, Android/Wasm client code stays in Rust/Roc/Kotlin, while `wazero` applies exclusively to any Go-based infrastructure tooling (`Fleet` / Kubernetes controllers / CLI utilities).

## 5. Concrete Relevance & Actionable Ideas for `developing-today/code`

1. **Use `wazero >= v1.12.0` only for dynamic Wasm plugins in Go tools**: If any Go-based `Fleet` or Kubernetes controller needs sandboxed, hot-reloadable user plugins without `cgo`, pin `wazero >= v1.12.0` (ensuring ARM64 `getisar0` safety, compiled-module refcounting, and Wasm 3.0 progress).
2. **Avoid `wazero` for static C/C++ wrappers in Go**: Following `wasilibs/go-re2`'s July–September 2026 retirement of `wazero` in favor of `wasm2go`, prefer native Rust/Go implementations or AOT transpilation over embedding a Wasm JIT just to call a fixed C/C++ library.
3. **Keep Rust/Roc plugin hosts on Wasmtime 48 LTS / Extism / Hyperlight-Wasm**: For `id`, `Roc`, and Rust-native `Launchpad`/`Fleet` services, Wasmtime's WIT Component Model, Cranelift backend, and Hyperlight double-sandbox remain strictly superior.

## Related Catalog Entries

- [Extism v1.12 to Wasmtime 48 LTS (2025–2026): Wasm Plugin Pool, Fuel, Helm 4, and Component Model Trade-Offs](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)
- [Extism vs. Wasmtime WIT and Hyperlight-Wasm for `id`, `Fleet`, and `Roc` Plugins](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)
- [Hyperlight-Wasm 0.2.0 Double Sandbox vs. Bare Wasmtime for `Fleet` and `Roc` Plugins](./hyperlight-wasm-020-double-sandbox-vs-bare-wasmtime-for-fleet-and-roc-plugins-2026.md)
- [Cranelift 0.138, AEGraph, ISLE, VeriISLE CI (OOPSLA'25), and Winch vs. LLVM for Rust, Roc, and Wasmtime](./cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026.md)
- [Rust `bindgen 0.73.2` and `cbindgen 0.29.3` vs. Diplomat and UniFFI for `id` and `Roc` C ABI](./rust-bindgen-0732-and-cbindgen-0293-vs-diplomat-and-uniffi-for-id-and-roc-c-abi-2026.md)
- [glibc 2.43 to 2.44 & Dec 2026 Dynamic Linker Breakthroughs: `mfixup`, Chained Fixups, Direct Binding, and `ld.so`/`libc` Decoupling](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)
