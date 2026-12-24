# Starter Draft: WASI 0.3.0 Completion-Based Async & `wasm32-wasip3` Plugin ABI for id & Fleet

- **Slug**: `wasi-03-completion-async-and-wasip3-plugin-abi-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b053`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [WASI 0.3.0 Native Async, Wasmtime 46+, `jco` & Rust 1.100 `wasm32-wasip3` (Late-2026 Refresh)](./wasmtime-component-model-wasi-03-async-and-jco-2026-refresh.md)

## Open Questions to Verify in Next Pass

1. **Rust `1.100` `wasm32-wasip3` + `wit-bindgen 0.46+` Prototype**: Build a minimal async streaming plugin (HTTP or event stream) targeting `wasm32-wasip3` and run it in both Wasmtime `46+` and `jco` in the browser.
2. **Fuel & Epoch Interruption with Native Async**: Verify how Wasmtime's fuel metering and epoch interruption behave across suspended `future<T>`/`stream<T>` tasks in multi-tenant Fleet sandboxes.
