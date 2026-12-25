# Microsoft Hyperlight (`0.16`–`0.20.0`, 2025–2026): OS-Free Micro-VMs, `hyperlight-wasm`, `hyperlight-unikraft` & `aarch64`

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [hyperlight-dev/hyperlight-wasm GitHub Releases (`v0.11`–`v0.20.0`, Nov 2025 – Dec 2026)](https://github.com/hyperlight-dev/hyperlight-wasm/releases)
  - [hyperlight-dev/hyperlight `CHANGELOG.md` (`0.19.0`, Nov 4, 2026)](https://github.com/hyperlight-dev/hyperlight/blob/main/CHANGELOG.md)
  - [Microsoft Open Source Blog — Hyperlight Wasm: Fast, Secure, and OS-Free (Mar 26, 2025)](https://opensource.microsoft.com/blog/2025/03/26/hyperlight-wasm-fast-secure-and-os-free/)
  - [CNCF Blog — Run Linux Applications in Hypervisor-Isolated Micro-VMs with `hyperlight-unikraft` (Nov 9, 2026)](https://www.cncf.io/blog/2026/11/09/run-linux-applications-in-hypervisor-isolated-micro-vms-with-hyperlight/)

## Executive Summary

**Microsoft Hyperlight** (a **CNCF Sandbox** project written in Rust) executes untrusted functions inside **OS-free, virtual-device-free micro-VMs** that expose only a raw linear slice of memory and a vCPU—driving VM isolation startup down to a few milliseconds. Between March 2025 and December 2026 (`v0.11` through **`v0.20.0`**, Dec 9, 2026), the Hyperlight ecosystem expanded into three guest families—**`hyperlight-wasm`** (double-layered Wasmtime Component Model + hardware VM isolation), **`hyperlight-js`**, and **`hyperlight-unikraft`** (Nov 2026, running unmodified Linux binaries)—while adding **`aarch64` support**, configurable snapshot scratch sizes, Wasmtime `48.0.11` / LTS `36.0.24` tracking, and experimental C and `.NET` component APIs.

## Architecture: Double-Layer Hardware + Wasm Isolation

1. **No Guest OS, No Virtual Devices**: Traditional micro-VMs still boot a guest kernel and emulated virtio devices. Hyperlight strips both away—handing the guest only linear memory and CPU execution, mediated by explicit host-function callbacks.
2. **`hyperlight-wasm` Defense-in-Depth**: Combines **WebAssembly Component Model + WIT interfaces** (AOT-compiled via `hyperlight-wasm-aot compile --component`) with a Hyperlight VM boundary. Even if an attacker exploits a Wasm runtime/JIT vulnerability, they remain trapped inside a hardware-isolated micro-VM without kernel syscalls or devices.
3. **Late-2026 Milestones (`0.18.0` -> `0.20.0`)**:
   - **`0.18.0` (Nov 10, 2026)**: Removed x64-only exception-handling assumptions and landed **`aarch64` support** (`#562`).
   - **`0.19.0` (Nov 4–20, 2026)**: Added `Sandbox::snapshot_with_options` with `SnapshotOptions::scratch_size`, `platform::dicachesync()` fix (`#578`), `experimental-build-runtime` in `hyperlight-wasm-aot`, and experimental C API + `.NET` component packages (`#564`).
   - **`0.20.0` (Dec 9, 2026)**: Updated `hyperlight-wasm` to Hyperlight `v0.20.0`, tracked both **Wasmtime `48.0.11`** and **Wasmtime LTS `36.0.24`** (LTS default), moved off `cargo-component` (`#582`) to upstream Rust targets (`#581`), and added Windows x64 `.NET Framework 4.7.2` support.
4. **`hyperlight-unikraft` (Nov 9, 2026)**: Bridges the compatibility gap for existing Linux executables by running unmodified Linux applications inside Unikraft-backed Hyperlight micro-VMs in a few milliseconds.

## Relevance to `developing-today/code`

For **`fleet`** multi-tenant plugin execution or untrusted **ROC Arcade / user-submitted Wasm modules** running server-side, `hyperlight-wasm` `0.20.0` provides hardware-backed defense-in-depth over bare Wasmtime—now spanning both `x86_64` and `aarch64` hosts—without paying full Linux VM boot latency.

## Related Research

- Starter synthesis: [Hyperlight Wasm `0.20` Double Sandbox vs. Bare Wasmtime for `fleet` & Roc Plugins](./hyperlight-wasm-020-double-sandbox-vs-bare-wasmtime-for-fleet-and-roc-plugins-2026.md)
- Companion Wasm toolchain docs: [`wasm-tools` & Wasmtime Component Model Pipeline](./wasm-tools-wasm-smith-and-wasmtime-component-model-linker-pipeline-2026.md) and [Binaryen `wasm-opt` (`version_125`–`134.a`)](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
