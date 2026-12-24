# Research Supplement: `rustc -Z macro-backtrace` -- Full Macro Expansion Backtraces

- **Batch**: `21513-b369` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I487`-`I489`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: `rust-lang/rust` Issue `#97361` & `rustc` Diagnostics (`-Z macro-backtrace`) -- https://github.com/rust-lang/rust/issues/97361 (see also `doc.rust-lang.org/rustc/lints/listing/warn-by-default.html`)

## 1. Purpose and `rustc` vs. Cargo Invocation Pitfall (I487)

By default, `rustc` collapses nested `macro_rules!`, `#[derive(...)]`, and attribute procedural macro frames in error diagnostics, appending the hint `(in Nightly builds, run with -Z macro-backtrace for more info)`:

- **Key Invocation Rule**: `-Z macro-backtrace` is a **`rustc` flag, NOT a `cargo` CLI flag**. Running `cargo +nightly -Z macro-backtrace build` fails with `error: unknown -Z flag specified: macro-backtrace`.
- **Correct Nightly Invocations**:
  - Target crate only: `cargo +nightly rustc -- -Z macro-backtrace` (or `--tests` / `--lib`).
  - Full workspace / dependency graph: `RUSTFLAGS="-Z macro-backtrace" cargo +nightly check`.
  - Direct compiler invocation: `rustc +nightly -Z macro-backtrace src/lib.rs`.

## 2. Diagnostic Expansion Behavior and Complementary Tools (I488)

- **Uncollapsed Span Chains**: With `-Z macro-backtrace`, `rustc` prints every intermediate macro call site and expansion definition span from the innermost failing token all the way out to the user-authored invocation site, including cross-crate macro definitions.
- **Interaction with Opaque Diagnostics**: Compiler-internal opaque diagnostic wrappers are bypassed under `-Z macro-backtrace`, exposing underlying span origins for macro authors debugging hygiene or type-inference failures.
- **Complementary Inspection**: Pair `-Z macro-backtrace` (which preserves compiler spans and type errors) with `-Z unpretty=expanded` or `cargo expand` when inspecting the full generated token stream.

## 3. Spec-Gen Invariants and Test Targets (I489)

- **Macro Diagnostic & Toolchain Test Targets**:
  1. Verify invoking `cargo +nightly -Z macro-backtrace check` fails cleanly as an unknown Cargo unstable flag, whereas `cargo +nightly rustc -- -Z macro-backtrace` forwards the flag to `rustc`.
  2. Verify a 3-level nested `macro_rules!` type error omits intermediate frames without `-Z macro-backtrace` and prints all 3 expansion frames when `-Z macro-backtrace` is enabled.
  3. Verify `RUSTFLAGS="-Z macro-backtrace"` preserves normal exit status (`0`) on warning-free crates with zero runtime codegen impact.
  4. Verify attribute proc-macro errors surface both the macro attribute site and the generated item span under `-Z macro-backtrace`.
