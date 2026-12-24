# Research Supplement: Cargo `cargo check` -- Fast Frontend Verification & Target Scoping

- **Batch**: `21513-b175` (`code-producer-seat`)
- **Track / Cells**: Track I (`I229`-`I231`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo check`](https://doc.rust-lang.org/cargo/commands/cargo-check.html) and [The Cargo Book: Optimizing Build Performance](https://doc.rust-lang.org/cargo/guide/build-performance.html), detailing how `cargo check` accelerates edit-compile-fix loops, why default invocations omit test/bench targets, and how to combine `--workspace` and `--all-targets` for complete workspace diagnostics.

## 2. Frontend Diagnostics & Default vs `--all-targets` Scope (`I229`)

- **Fast local package verification**: `cargo check` runs the Rust compiler frontend (parsing, macro expansion, name resolution, type checking, borrow checking) on the local package without producing executable binaries, returning exit code `101` when Cargo fails to complete.
- **Hidden gap in default target selection**: Plain `cargo check` validates library and binary targets but does **not** compile unit tests, integration tests, benchmarks, or examples. Passing `cargo check --all-targets` expands verification to include unit tests (`#[cfg(test)]`), integration tests, examples, and benches in one pass.

## 3. Workspace Scope & Unused Dependency Diagnostics (`I230`)

- **Virtual vs non-virtual workspaces**: In a non-virtual workspace, plain `cargo check` only checks the root package unless `--workspace` is specified. Combining `cargo check --workspace --all-targets` ensures every member crate and its test/example targets remain compilable after shared API refactors.
- **Unused dependency detection**: As documented in The Cargo Book's build-performance guide, running:
  `CARGO_LOG=cargo::diagnostics::rules::unused_dependencies=debug cargo check --workspace --all-targets`
  surfaces potentially unused dependencies across workspace crates so teams can trim compile-time dependency graphs.

## 4. Layering `cargo check` in Local Dev & CI Pipelines (`I231`)

- **Fast-fail CI gate**: Pairing `cargo fmt --all --check` and `cargo check --workspace --all-targets` (or `cargo clippy --workspace --all-targets`) ahead of full release builds and `cargo test --workspace` catches syntax, borrow-checker, and test-harness breakage in seconds before spending CI minutes on LLVM codegen and linking.
- **Complementing `cargo fix`**: `cargo fix` uses the same target-selection model as `cargo check --all-targets`, so running `cargo check --workspace --all-targets` cleanly mirrors what automated edition or lint fixes will touch.

## 5. Actionable Engineering Takeaways

1. **Default to `cargo check --workspace --all-targets` before committing refactors**: Prevents broken `#[cfg(test)]` modules or examples from slipping past plain `cargo check`.
2. **Audit workspace dependency bloat with `CARGO_LOG=cargo::diagnostics::rules::unused_dependencies=debug`**: Pruning unused crates speeds up both `cargo check` and full builds.
3. **Use `cargo check` as a fast pre-codegen gate, not a substitute for `cargo test`**: Frontend checking catches type/borrow errors rapidly, while runtime logic and linker/FFI issues still require full build and test execution.

## 6. References

- [The Cargo Book: `cargo check` Command Reference](https://doc.rust-lang.org/cargo/commands/cargo-check.html)
- [The Cargo Book: Optimizing Build Performance (`unused_dependencies` diagnostics)](https://doc.rust-lang.org/cargo/guide/build-performance.html)
- [Oracle Man Pages: `cargo-fix` Target Selection Parity with `cargo check --all-targets`](https://docs.oracle.com/cd/E88353_01/html/E37839/cargo-fix-1.html)
