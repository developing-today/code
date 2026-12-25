# Hyperlight Wasm `0.20` Double Sandbox vs. Bare Wasmtime for `fleet` & Roc Plugins

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

When executing untrusted user-submitted Wasm components or Roc-compiled plugins on `fleet` servers, when does **`hyperlight-wasm` `0.20.0`** (OS-free micro-VM + Wasmtime) justify its extra hypervisor requirement over bare **Wasmtime**?

## Selection Heuristic

- **Bare Wasmtime (`36.x` LTS / `48.x`)**: Best for trusted or single-tenant in-process plugins (e.g., local ROC Arcade host, browser/Android clients where KVM/Hyper-V is unavailable).
- **`hyperlight-wasm 0.20.0` (`x86_64` + `aarch64`)**: Best for multi-tenant `fleet` edge/cloud workers running third-party Wasm components where hardware VM isolation protects against JIT/Spectre escapes in a few milliseconds.
- **`hyperlight-unikraft`**: Best when sandboxing unmodified Linux binaries (e.g., native CLI tools or C/Zig helpers) without porting them to WASI.

## Related Research

- Primary deep dive: [Microsoft Hyperlight (`0.16`–`0.20.0`, 2025–2026)](./microsoft-hyperlight-016-to-020-2025-2026-os-free-micro-vm-hyperlight-wasm-unikraft-and-aarch64-2026.md)
- Companion Wasm runtime: [`wasm-tools` & Wasmtime Component Model Pipeline](./wasm-tools-wasm-smith-and-wasmtime-component-model-linker-pipeline-2026.md)
