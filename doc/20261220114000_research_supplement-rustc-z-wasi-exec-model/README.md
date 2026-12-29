# Research Supplement: `rustc` `-Z wasi-exec-model` Compiler Flag

- **Batch / Track / Cells**: `21513-b441` / Track I / `I583-I585`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Unstable Book, "Compiler Flags: `wasi-exec-model`" (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/wasi-exec-model.html`)

## 1. WASI Execution Models: `command` vs. `reactor`

On WASI WebAssembly targets (such as `wasm32-wasip1`), the unstable `-Z wasi-exec-model` flag selects which WASI execution model the compiler and linker emit:

1. **`command` (default for executables)**: Produces a single-shot CLI-style WASI module exporting `_start`. The host instantiates the module, invokes `_start` once (running global constructors, `main`, and destructors/cleanup), and discards the instance afterward.
2. **`reactor`**: Produces a long-lived library/service WASI module exporting `_initialize` instead of `_start`. The host invokes `_initialize` once to set up runtime state and global constructors, and may then call exported functions repeatedly across the lifetime of the WebAssembly instance without tearing down linear memory between calls.

## 2. Practical Usage and Linker Considerations

- **Plugin & Embedded Workloads**: Use `-Z wasi-exec-model=reactor` (typically with `cdylib` crate output) when embedding Rust WASI modules as reusable plugins, HTTP handlers, or stateful workers called multiple times by a host runtime.
- **Entrypoint Hygiene**: In `reactor` mode, hosts must call `_initialize` before invoking any other export; calling `_start` on a reactor or re-invoking `_start` on a command violates the WASI execution contract.

## 3. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.
