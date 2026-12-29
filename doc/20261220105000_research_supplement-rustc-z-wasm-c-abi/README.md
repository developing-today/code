# Research Supplement: `rustc` `-Z wasm-c-abi` Compiler Flag

- **Batch / Track / Cells**: `21513-b439` / Track I / `I580-I582`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Unstable Book, "Compiler Flags: `wasm-c-abi`" (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/wasm-c-abi.html`)

## 1. Purpose: Spec-Compliant C ABI on `wasm32-unknown-unknown`

Historically, Rust's `wasm32-unknown-unknown` target diverged from the WebAssembly tool-conventions C ABI used by Clang/LLVM (for example, in how certain `#[repr(C)]` structs and multi-field aggregates were passed or returned across `extern "C"` boundaries). That divergence caused subtle ABI mismatches when linking Rust code with C/C++ objects compiled for `wasm32-unknown-unknown`.

The unstable `-Z wasm-c-abi` flag controls whether `rustc` uses the spec-compliant WebAssembly C ABI when compiling for `wasm32-unknown-unknown`, enabling binary-compatible `extern "C"` interoperability with Clang and other standard WebAssembly C toolchains.

## 2. Operational Semantics and Interoperability

- **Target Scope**: Applies specifically to `wasm32-unknown-unknown` (`wasm32-wasip1` / `wasm32-wasi` targets already follow the standard WebAssembly C ABI).
- **Modes**: Selects between the legacy non-standard Rust `wasm32-unknown-unknown` ABI and the spec-compliant C ABI (`spec`).
- **Crate Graph Consistency**: Because `extern "C"` calling conventions affect function signatures across FFI boundaries, all crates and linked C/C++ artifacts in a single WebAssembly module must agree on the same C ABI; mixing legacy and spec-compliant objects can trigger WebAssembly signature validation errors or silent argument corruption.

## 3. Practical Considerations for `developing-today/code`

- When building hybrid Rust + C/Wasm modules or auditing `wasm-bindgen` / FFI boundaries on `wasm32-unknown-unknown`, confirm which C ABI mode the toolchain defaults to so struct-by-value signatures remain consistent across Rust and C compilation units.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.
