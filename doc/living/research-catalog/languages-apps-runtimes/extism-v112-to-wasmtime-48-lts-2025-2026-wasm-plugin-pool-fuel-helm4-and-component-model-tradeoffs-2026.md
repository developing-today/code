# Extism (`v1.12`–Dec 2026 / Wasmtime 48 LTS): Universal Wasm Plugin Runtime, `Pool`, Fuel Limits, Helm 4 & Component Model Trade-Offs

- **Slug**: `extism-v112-to-wasmtime-48-lts-2025-2026`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch**: `lane3-b047` (`research-library-lane3-b047-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Extism vs. Wasmtime WIT & Hyperlight Wasm for `id`, `fleet` & Roc Plugins](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)
  - [Microsoft Hyperlight (`0.16`–`0.20.0`, 2025–2026): OS-Free Micro-VMs & `hyperlight-wasm`](./microsoft-hyperlight-016-to-020-2025-2026-os-free-micro-vm-hyperlight-wasm-unikraft-and-aarch64-2026.md)

## 1. Executive Summary & 2025–Dec 2026 State

**Extism** (by Dylibso) is an open-source, cross-language WebAssembly plugin framework that wraps underlying Wasm runtimes (Wasmtime in Rust/C/Python/Node/.NET; pure-Go Wazero in Go) behind a uniform host-SDK / Plugin Development Kit (PDK) linear-memory ABI ([`extism/extism` Releases](https://github.com/extism/extism/releases), [Zylos Wasm Sandboxing — Mar 12, 2026](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/)).

Key 2025–Dec 2026 releases progressed from `v1.12.0` (`Pool` type for concurrent plugin instances) and `v1.13.0` (Nov 25, 2025: Wasmtime exceptions support `#880`, `CompiledPlugin` with fuel limits `#883`) to the **December 5, 2026** release upgrading the Rust core to **Wasmtime 48 (LTS)** (`#912`), enabling `no-default-features` compilation (`#904`), and requiring thread-safe `UserData` inside Rust `Pool` instances ([`extism/extism` Releases](https://github.com/extism/extism/releases)).

## 2. Architecture & Real-World Adoption (Helm 4 & `mcp.run`)

- **Linear-Memory Host/Guest ABI**: Rather than forcing raw `uint32` pointer/length marshaling across every language, Extism standardizes host-managed linear memory blocks (`alloc`/`free`/`load`/`store`), host-function registration, manifest-scoped capabilities (allowed hosts, paths, config), and `XTP Bindgen` polyglot codegen.
- **Helm 4 Case Study (`H4HIP-0026`)**: Helm 4 selected **Extism** over raw Wazero and over WASI Preview 2 / Component Model for its new Wasm plugin types (`download`, `postrender`, `cli`) because pure-Go Wazero did not yet support the Component Model without CGo-linking Wasmtime, whereas Extism delivered zero-CGo Windows/Linux/macOS cross-compilation and sandboxed plugins immediately (deferring Component Model to a future Helm 5) ([Helm HIP-0026](https://helm.sh/community/hips/hip-0026)).
- **AI Agent Tool Isolation (`mcp.run`)**: `mcp.run` uses Extism to sandbox Model Context Protocol (MCP) servers inside constrained Wasm modules with explicit capability manifests ([Zylos Wasm Sandboxing](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/)).

## 3. Benchmarks & Resource Characteristics

- **Wasmtime Baseline**: Cold starts of ~1–5 ms (typically ~3 ms on Wasmtime; ~0.5 ms demonstrated for precompiled Wasm functions in Fermyon demos), 500 KB–5 MB compiled module sizes, 1–15 MB instance RAM, and ~80–95% of native C compute throughput ([Zylos Wasm Sandboxing](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/), [WebAssembly in 2026](https://nextghost.digitalpress.blog/webassembly-in-2026-from-browser-sandbox-to-cloud-native-backbone/)). _Note_: Treat vendor-cited 0.5 ms cold-start figures as precompiled best-case upper bounds.
- **Precompilation & Fuel**: `CompiledPlugin` with fuel limits (`#883`) lets hosts compile `.wasm` once and cap guest CPU instructions deterministically per call.

## 4. Failure Modes & Trade-Offs

1. **Component Model / WIT Gap**: Extism's byte-buffer ABI lacks the Wasm Component Model's canonical typed interfaces, resource handles, and cross-component linking (`wasi:http`, `wasi:cli`, WASI 0.2/0.3 async). In pure-Rust hosts that already depend on Wasmtime, raw `wasmtime::component::bindgen!` + WIT avoids an extra abstraction layer.
2. **Pool API Stability**: Upstream explicitly notes that `Pool` has not been formally stabilized as part of the semver API (the Dec 2026 release required `UserData` to be thread-safe in Rust `Pool`s).
3. **Software-Only Isolation**: Like bare Wasmtime, Extism provides software sandboxing (not hardware hypervisor isolation like Hyperlight Wasm) — sufficient for trusted/semi-trusted user plugins, not hostile multi-tenant workloads without additional OS/hypervisor layers.

## 5. Cross-Platform, Wasm & Android Implications

- **Polyglot Hosts**: Runs on Linux, macOS, Windows, and inside Rust/Go/Python/Node/.NET hosts; Go hosts benefit most via pure-Go Wazero (zero CGo).
- **Android / Browser**: Browser hosts can load Extism plugins via JS SDK, while pure-Rust Android/desktop hosts (`id`) should weigh Extism's simplicity against native Wasmtime WIT or Roc's own host ABI.

## 6. Concrete Relevance to `developing-today/code`

- **`id` / `launchpad` / `super`**: Use **Extism** if you need third-party polyglot plugins (Go/JS/Python/Rust) hosted across non-Rust surfaces (like Go CLIs or Node tools). For **pure-Rust** hosts (`fleet`, `id` core), prefer direct **Wasmtime 48 LTS + WIT Component Model** (or **Hyperlight Wasm `0.20`** when hypervisor isolation is required).

## 7. Primary Citations

- [`extism/extism` GitHub Releases (`v1.12.0`, `v1.13.0`, Dec 5, 2026 Wasmtime 48 LTS)](https://github.com/extism/extism/releases)
- [Helm `H4HIP-0026` — Wasm Plugin System via Extism](https://helm.sh/community/hips/hip-0026)
- [Zylos — WebAssembly Sandboxing for AI Agent Runtime Isolation (Mar 12, 2026)](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/)
- [WebAssembly in 2026: From Browser Sandbox to Cloud-Native Backbone](https://nextghost.digitalpress.blog/webassembly-in-2026-from-browser-sandbox-to-cloud-native-backbone/)
