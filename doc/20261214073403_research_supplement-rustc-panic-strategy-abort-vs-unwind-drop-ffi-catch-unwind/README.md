# Research Supplement: Rust `rustc` `-C panic=abort` vs `-C panic=unwind`

- **Batch**: `21513-b148` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I193`-`I195`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The rustc Book: Codegen Options (`-C panic`)](https://doc.rust-lang.org/rustc/codegen-options/index.html) and [The Cargo Book: Profiles (`panic`)](https://doc.rust-lang.org/cargo/reference/profiles.html), detailing the runtime, destructor, FFI, and Cargo build-graph semantics of choosing `unwind` versus `abort` (and `immediate-abort`).

## 2. Codegen Options and Runtime Semantics (`I193`)

`rustc` exposes the panic strategy via `-C panic=<strategy>` (and Cargo via `[profile.<name>] panic = "unwind" | "abort"`):

| Strategy                           | Behavior on Panic                                   | Stack Unwinding / `Drop`                                           | Panic Hook Invoked     | `catch_unwind`                       |
| ---------------------------------- | --------------------------------------------------- | ------------------------------------------------------------------ | ---------------------- | ------------------------------------ |
| `unwind` (default on most targets) | Unwinds the panicking thread's stack frame by frame | Runs `Drop` destructors on all live values in the unwinding thread | Yes                    | Can intercept panics (returns `Err`) |
| `abort`                            | Terminates the entire process immediately           | No unwinding; `Drop` destructors do **not** run                    | Yes (before aborting)  | Never catches; process aborts        |
| `immediate-abort` (`rustc` flag)   | Terminates the process immediately                  | No unwinding; `Drop` destructors do **not** run                    | No (skips panic hooks) | Never catches; process aborts        |

- **Target defaults**: Even when Cargo specifies `panic = "unwind"`, targets that do not support unwinding (such as NVPTX or many bare-metal targets) always fall back to `abort`.
- **Binary size and codegen**: `panic = "abort"` eliminates landing pads and unwinding tables (`.eh_frame` / LSDA metadata for Rust frames), shrinking release binaries and enabling slightly more aggressive LLVM optimizations across calls that would otherwise have unwind edges.

## 3. Cargo Profile & Build-Graph Interactions (`I194`)

Per [The Cargo Book: Profiles](https://doc.rust-lang.org/cargo/reference/profiles.html):

- **Ignored for tests, benchmarks, build scripts, and proc macros**: The `rustc` test harness relies on unwinding to isolate individual `#[test]` panics (and `#[should_panic]` tests). Consequently, Cargo **ignores** `panic = "abort"` for tests, benchmarks, `build.rs` build scripts, and proc-macro crates.
- **Crate-graph uniformity**: All crates linked into a single binary must agree on panic strategy; mixing `panic=abort` dependencies with an `unwind` test binary forces Cargo to compile dependencies twice if `[profile.dev]` or `[profile.release]` uses `panic = "abort"`.
- **Workspace profile inheritance**: Setting `panic = "abort"` in root `[profile.release]` applies to all workspace members and cannot be overridden per-package in `[profile.release.package.<name>]`.

## 4. `Drop`, Lock Poisoning, and FFI Boundaries (`I195`)

- **Cleanup invariants**: Under `panic = "abort"`, temporary files, child processes, shared-memory locks, or hardware handles normally cleaned up in `Drop` are abandoned immediately on panic; services relying on `Drop` for external-resource cleanup must either stay on `unwind` or design crash-only recovery (e.g., OS-reaped locks, atomic renames).
- **Thread isolation & `catch_unwind`**: Multi-tenant servers, plugin hosts, or worker pools that isolate panicking tasks via `std::panic::catch_unwind` or per-thread panic recovery **require** `panic = "unwind"`; switching `[profile.release]` to `panic = "abort"` silently turns recoverable task panics into full-process crashes.
- **FFI boundaries**: Unwinding across an `extern "C"` boundary is undefined behavior (Rust aborts on modern toolchains for `extern "C"`, while `extern "C-unwind"` explicitly permits cross-language unwinding where ABI-compatible).

## 5. Actionable Engineering & Lint Takeaways

1. **Audit `catch_unwind` call sites against `Cargo.toml` profiles**: Flag repositories that call `std::panic::catch_unwind` in production code while configuring `panic = "abort"` in `[profile.release]`.
2. **Do not assume `#[should_panic]` tests validate `panic = "abort"` behavior**: Because Cargo ignores `panic = "abort"` during `cargo test`, integration tests for abort-on-panic behavior must spawn a release binary subprocess and assert non-zero/signal termination.
3. **Keep `panic = "unwind"` for request-serving daemons unless crash-only recovery is proven**: Reserve `panic = "abort"` for CLI binaries, embedded/WASM targets, or size-constrained tools where process termination is the intended fault domain.

## 6. References

- [The rustc Book: Codegen Options (-C panic)](https://doc.rust-lang.org/rustc/codegen-options/index.html)
- [The Cargo Book: Profiles (panic)](https://doc.rust-lang.org/cargo/reference/profiles.html)
