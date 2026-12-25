# Research Supplement: `rustc` `#[track_caller]` & `std::panic::Location::caller()`

- **Batch**: `21513-b126` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I163`-`I165`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes implicit caller-location propagation, ABI rules, and `Location` semantics from [Rust Standard Library: `#[track_caller]`](https://doc.rust-lang.org/std/attribute.track_caller.html), [Rust Compiler Development Guide: Implicit caller location](https://rustc-dev-guide.rust-lang.org/backend/implicit-caller-location.html), and [`std::panic::Location`](https://doc.rust-lang.org/beta/std/panic/struct.Location.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Implicit Caller Location Propagation (RFC 2091)

- **Blaming the Call Site**: Normally a `panic!` reports the file/line/column inside the function that invoked `panic!`. Annotating a function with `#[track_caller]` causes `rustc` to pass an implicit caller `Location` parameter so panics (like `Option::unwrap`, `Result::expect`, `Index::index`, or custom assertion helpers) blame the caller's line rather than library internals.
- **Transitive Propagation**: `core::panic::Location::caller() -> &'static Location<'static>` (itself `#[track_caller]`, wrapping the `caller_location` compiler intrinsic) walks up through any chain of `#[track_caller]` functions and returns the source location of the **outermost call site within a non-tracked function body**.
- **Non-Panic Use Cases**: Because `Location::caller()` is a regular `const fn`, libraries (such as async task spawners, allocators, or custom tracing instrumentation) can capture call-site metadata without panicking.

### 2.2 ABI Restrictions & `Location::file()` Caveats

- **Default `"Rust"` ABI Only**: `#[track_caller]` applies only to functions with the default `"Rust"` ABI and cannot be applied to `fn main` (or `extern "C"` FFI boundaries, which cannot accept the hidden caller-location parameter).
- **Host Path vs Target `&Path`**: `Location::file()` returns `&'a str` rather than `&Path` because it reflects the source path on the compiling host system (and can even vary for the same source file reached via `#[path = "..."]`), making it unsuitable to pass directly to `Path::new` when cross-compiling across platforms.

## 3. Architecture & Operational Guardrails

| Hazard                                                                         | Root Cause                                                                                                                  | Guardrail                                                                                                                       |
| ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Panic messages pointing to internal helper wrappers instead of user call sites | Missing `#[track_caller]` on one intermediate helper in the call chain                                                      | Annotate every wrapper layer between `panic!` / `unwrap()` and the public API boundary with `#[track_caller]`                   |
| Breaking C/FFI ABI or explicit tail-call assumptions                           | Placing `#[track_caller]` on non-`"Rust"` ABI functions or attempting explicit tail calls (`become`) into tracked functions | Restrict `#[track_caller]` to `"Rust"` ABI helpers and never treat tracked functions as ABI-identical to untracked `extern` fns |
| Treating `Location::file()` as a runtime filesystem path                       | Passing `location.file()` to `std::path::Path::new` or `fs::read` in deployed binaries                                      | Treat `Location::file()` strictly as diagnostic text, especially under cross-compilation or `--remap-path-prefix` builds        |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`track_caller` Attribute -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/attribute.track_caller.html)
- [Implicit caller location -- Rust Compiler Development Guide](https://rustc-dev-guide.rust-lang.org/backend/implicit-caller-location.html)
- [`std::panic::Location` -- Rust Standard Library Documentation](https://doc.rust-lang.org/beta/std/panic/struct.Location.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Panic messages pointing to internal helper wrappers instead of user call sites | Missing `#[track_caller]` on one intermediate helper in the call chain | Annotate every wrapper layer between `panic!` / `unwrap()` and the public API boundary with `#[track_caller]` |
  | Breaking C/FFI ABI or explicit tail-call assumptions | Placing `#[track_caller]` on non-`"Rust"` ABI functions or attempting explicit tail calls (`become`) into tracked functions | Restrict `#[track_caller]` to `"Rust"` ABI helpers and never treat tracked functions as ABI-identical to untracked `extern` fns |
  | Treating `Location::file()` as a runtime filesystem path | Passing `location.file()` to `std::path::Path::new` or `fs::read` in deployed binaries | Treat `Location::file()` strictly as diagnostic text, especially under cross-compilation or `--remap-path-prefix` builds |
