# Extism vs. Wasmtime WIT & Hyperlight Wasm for `id`, `fleet` & Roc Plugins

- **Slug**: `extism-vs-wasmtime-wit-hyperlight-starter`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch**: `lane3-b047` (`research-library-lane3-b047-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Extism (`v1.12`–Dec 2026 / Wasmtime 48 LTS) Deep Dive](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)
  - [Hyperlight Wasm `0.20` Double Sandbox vs. Bare Wasmtime](./hyperlight-wasm-020-double-sandbox-vs-bare-wasmtime-for-fleet-and-roc-plugins-2026.md)

## Plugin Boundary Matrix

| Option                                | Isolation Boundary                          | Interface Contract                               | Best Fit in `developing-today/code`                              |
| :------------------------------------ | :------------------------------------------ | :----------------------------------------------- | :--------------------------------------------------------------- |
| **Extism (Wasmtime 48 LTS / Wazero)** | Software Wasm sandbox + fuel limits         | Byte-buffer linear memory + XTP Bindgen          | Polyglot CLI/tool plugins (Go/JS/Rust hosts, MCP tool sandboxes) |
| **Wasmtime 48 LTS + WIT**             | Software Wasm sandbox                       | Typed Component Model (`bindgen!`, WASI 0.2/0.3) | Pure-Rust `id` & `launchpad` extensions                          |
| **Hyperlight Wasm `0.20`**            | Hardware micro-VM + Wasmtime double sandbox | WIT + AOT (`hyperlight-wasm-aot`)                | Untrusted multi-tenant `fleet` user functions                    |
