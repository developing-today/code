# Research Supplement: `rustc -Z track-diagnostics` and `DiagCtxt` Tracking (I490-I492)

- **Batch**: `21513-b371` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Rust Compiler Development Guide, _Errors and lints_, https://rustc-dev-guide.rust-lang.org/diagnostics.html
  - Rust Compiler Development Guide, _Debugging the compiler_, https://rustc-dev-guide.rust-lang.org/compiler-debugging.html
  - `rust-lang/rust`, `compiler/rustc_errors/src/lib.rs`, https://github.com/rust-lang/rust/blob/master/compiler/rustc_errors/src/lib.rs

## 1. Purpose and Mechanism (`#[track_caller]`)

`-Z track-diagnostics` is a nightly-only `rustc` debugging flag that prints the compiler source file and line number where each diagnostic was created directly alongside the emitted error or warning.

- **Implementation**: Diagnostic constructors in `rustc_errors` (such as `Diag::new` and `delayed_bug`) are annotated with `#[track_caller]`. When `DiagCtxt` has `track_diagnostics` enabled (`-Z track-diagnostics` or `-Z track-diagnostics=y`), `rustc` captures `std::panic::Location::caller()` at diagnostic construction and renders it as an extra note attached to the diagnostic.
- **Usage**:
  ```bash
  RUST_BACKTRACE=1 rustc +nightly -Z track-diagnostics file.rs
  ```

## 2. Companion `DiagCtxt` Debugging Flags in `rustc_errors`

`DiagCtxt` in `compiler/rustc_errors/src/lib.rs` coordinates several orthogonal debugging knobs used together when investigating compiler diagnostics or ICEs:

| Flag                            | `DiagCtxt` Field / Behavior                                               | Debugging Use Case                                                                                                                                                |
| ------------------------------- | ------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-Z track-diagnostics`          | Attaches `#[track_caller]` creation location to every emitted diagnostic. | Quickly jump to the exact `rustc_*` crate and line constructing a confusing error or lint.                                                                        |
| `-Z deduplicate-diagnostics=no` | Controls `deduplicate_diagnostics: bool` (default `true`).                | Reveals suppressed duplicate diagnostics with a note (`duplicate diagnostic emitted due to -Z deduplicate-diagnostics=no`) when hunting redundant emission sites. |
| `-Z treat-err-as-bug[=N]`       | Calls `panic_if_treat_err_as_bug()` after the `N`-th error.               | Forces an intentional ICE with a full Rust backtrace at the exact error emission site.                                                                            |
| `-Z macro-backtrace`            | Controls `macro_backtrace: bool`.                                         | Expands full macro invocation chains alongside the tracked compiler emission site.                                                                                |

## 3. `DiagCtxt` Guarantees and Delayed Bugs

- **`ErrorGuaranteed` Accounting**: `rustc_errors` tracks emitted errors in `err_guars` (`Vec<(ErrorGuaranteed, ThreadId)>`) and lint errors in `lint_err_guars` so downstream compiler passes can rely on type-level proof that an error was already reported before emitting fallbacks or suppressing cascading failures.
- **Delayed Bugs (`Level::DelayedBug`)**: Created via `#[track_caller] pub fn delayed_bug(...)` (formerly `delay_span_bug`), capturing a `std::backtrace::Backtrace` so that if compilation succeeds without any normal user-facing error, `DiagCtxtInner::drop` flushes the delayed bug as an ICE pointing back to the invariant violation.

## 4. Engineering Takeaways

1. **Use `-Z track-diagnostics` before grepping `rustc` error strings**: diagnostic text is increasingly localized via Fluent translation files, making string grep unreliable, whereas `#[track_caller]` pinpoints the exact constructor call site immediately.
2. **Pair `-Z track-diagnostics` with `-Z deduplicate-diagnostics=no`** when fixing UI tests that emit duplicate errors from multiple type-checking passes.
3. **Adopt `#[track_caller]` + deduplication flags in custom compilers/linters**: recording emission-site metadata behind an opt-in debug flag dramatically cuts triage time without affecting production diagnostic output.

- Rust Compiler Development Guide, _Errors and lints_, https://rustc-dev-guide.rust-lang.org/diagnostics.html
- Rust Compiler Development Guide, _Debugging the compiler_, https://rustc-dev-guide.rust-lang.org/compiler-debugging.html
  | Flag | `DiagCtxt` Field / Behavior | Debugging Use Case |
  | --- | --- | --- |
  | `-Z track-diagnostics` | Attaches `#[track_caller]` creation location to every emitted diagnostic. | Quickly jump to the exact `rustc_*` crate and line constructing a confusing error or lint. |
  | `-Z deduplicate-diagnostics=no` | Controls `deduplicate_diagnostics: bool` (default `true`). | Reveals suppressed duplicate diagnostics with a note (`duplicate diagnostic emitted due to -Z deduplicate-diagnostics=no`) when hunting redundant emission sites. |
  | `-Z treat-err-as-bug[=N]` | Calls `panic_if_treat_err_as_bug()` after the `N`-th error. | Forces an intentional ICE with a full Rust backtrace at the exact error emission site. |
  | `-Z macro-backtrace` | Controls `macro_backtrace: bool`. | Expands full macro invocation chains alongside the tracked compiler emission site. |
