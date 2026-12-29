# Research Supplement: `rustc -Z proc-macro-backtrace`

- **Batch**: `21513-b475` (`offset-producer-seat`, Track I: `I628-I630`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book, `proc_macro_backtrace`: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/proc-macro-backtrace.html
  - `rustc` UI test `tests/ui/proc-macro/load-panic-backtrace.rs`: https://sources.debian.org/src/rustc/1.98.1%2Bdfsg1-1~bpo13%2B1/tests/ui/proc-macro/load-panic-backtrace.rs
  - Cargo build-dependency debuginfo discussion (`rust-lang/cargo#10481`): https://github.com/rust-lang/cargo/issues/10481

## Overview

`-Z proc-macro-backtrace` is an unstable nightly `rustc` compiler flag that enables panic backtraces during procedural macro execution (default: `no`). The feature has no tracking issue and is treated as an internal diagnostic switch rather than a stabilization candidate.

## Behavior and Diagnostics Model

1. **Default Suppression**: By default, when a procedural macro panics during expansion, `rustc` catches the unwind and reports the panic message without printing a stack backtrace inside the proc-macro crate.
2. **Enabling Panic Backtraces**: Passing `-Z proc-macro-backtrace` instructs `rustc` to surface the backtrace for panics raised during proc-macro execution. In compiler UI tests (`load-panic-backtrace.rs`), this is exercised with unwind support (`needs-unwind`) alongside `RUST_BACKTRACE` control.
3. **Debuginfo Interaction**: As noted in `rust-lang/cargo#10481`, meaningful frame locations and inlined source lines in a proc-macro backtrace depend on debuginfo being retained for the proc-macro crate (for example, `-C debuginfo=1` without stripping symbols).
4. **Distinction from `-Z macro-backtrace`**: `-Z proc-macro-backtrace` targets runtime panics inside procedural macro code, whereas `-Z macro-backtrace` expands nested macro call-site spans in compiler diagnostics.

## Relevance to `developing-today/code`

- **Compile-Time Failure Triage**: When authoring or upgrading derive/attribute macros in Rust workspaces, `-Z proc-macro-backtrace` separates proc-macro implementation panics from user syntax errors without modifying the macro crate.
- **CI vs. Local Ergonomics**: Keeping default proc-macro debuginfo lean in release or CI builds while enabling `-Z proc-macro-backtrace` locally on nightly avoids unnecessary `.so` size inflation while preserving root-cause stack traces when debugging macro failures.
- **Error-Handling Guidance**: Production procedural macros should return structured compile errors (e.g., `syn::Error::to_compile_error`) rather than panicking, reserving `-Z proc-macro-backtrace` for unexpected invariant violations during development.
