# Cargo Target Runners (`target.<triple>.runner` & `CARGO_TARGET_<TRIPLE>_RUNNER`)

- **Batch**: `21513-b252` (`Track I`, cells `I331`-`I333`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - The Cargo Book -- Configuration (`target.<triple>.runner`): https://doc.rust-lang.org/cargo/reference/config.html#targettriplerunner
  - `cargo-nextest` Target Runners Guide (Precedence, Cross-Compilation & Stdout Rules): https://nexte.st/docs/features/target-runners/
  - Rust WebAssembly Target Runner Discussion (`wasm32-unknown-unknown`): https://github.com/rustwasm/team/issues/173

## 1. Purpose & Configuration Precedence

When running `cargo run`, `cargo test`, or `cargo bench` for a non-native target triple (or under a custom runtime wrapper such as `wine`, `qemu-user`, `wasmtime`, or `wasm-bindgen-test-runner`), Cargo intercepts execution of the compiled binary and invokes the configured **target runner** with the binary path and arguments appended (`<runner> [runner-args...] <binary> [binary-args...]`).

Configuration accepts either a string or an array of strings (executable plus fixed arguments) and follows standard Cargo precedence:

1. **Environment variable (highest precedence)**: `CARGO_TARGET_<TRIPLE>_RUNNER` (with `<TRIPLE>` uppercased and hyphens replaced by underscores, e.g., `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine`).
2. **Exact triple table in `.cargo/config.toml`**:
   ```toml
   [target.x86_64-pc-windows-msvc]
   runner = "wine"
   ```
3. **Config-expression table in `.cargo/config.toml`**: `[target.'cfg(...)']` matching the target platform.

## 2. Cross-Compilation Host vs. Target Split

When cross-compiling from a host (for example, `x86_64-unknown-linux-gnu`) to a target (for example, `x86_64-pc-windows-msvc`), Cargo and `cargo-nextest` keep host and target runners strictly separate:

- **Host-only tests (such as `proc-macro` crate tests)** execute under `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER` (or directly on the host if unset).
- **Target tests and binaries** execute under `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER`.

For WebAssembly targets (`wasm32-unknown-unknown`, `wasm32-wasip1`), setting `target.wasm32-unknown-unknown.runner` allows `cargo test --target wasm32-unknown-unknown` to execute standard `libtest` binaries inside a JS/Wasm runtime without replacing Cargo's test workflow.

## 3. Operational Pitfalls & Hygiene

- **Never write runner diagnostics to `stdout`**: Test harnesses (especially `cargo-nextest` during its `--list` discovery phase and JSON-parsing CI tools) parse `stdout` strictly. Any debugging logs emitted by a custom wrapper script MUST be redirected to `stderr` (`>&2`) or a file.
- **macOS SIP environment sanitization**: On macOS, shell-script target runners can have dynamic linker variables (`DYLD_*`) stripped by System Integrity Protection (SIP); compiled wrapper binaries or nextest's `NEXTEST_DYLD_*` pass-through are required when custom library paths are needed.
- **Coarse granularity**: Target runners apply uniformly to all binaries for a given target triple; per-test or per-binary wrapper overrides require tooling such as `cargo-nextest` wrapper scripts.
