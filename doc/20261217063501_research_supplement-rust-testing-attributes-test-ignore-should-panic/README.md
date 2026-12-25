# Research Supplement: Rust Testing Attributes (`#[test]`, `#[ignore]`, `#[should_panic]`)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b287` / `offset-producer-seat` / Track D (`D379`-`D381`)
- **Primary Source**: [Testing - The Rust Reference](https://doc.rust-lang.org/reference/attributes/testing.html)

## 1. Attribute Contracts and Semantics

Rust's built-in test harness defines three core testing attributes documented in Section 7.1 of the Rust Reference:

1. **`#[test]` (`attributes.testing.test`)**:
   - Marks a function to be executed as a unit or integration test under `--test` compilation.
   - Only the first use of `#[test]` on a function has effect.
   - Supported return contracts via `std::process::Termination`:
     - Functions returning `()` pass if they terminate without panicking.
     - Functions returning `Result<(), E>` pass if they return `Ok(())` and fail on `Err(_)`.
     - Functions returning `ExitCode` pass on `ExitCode::SUCCESS` and fail on `ExitCode::FAILURE`.
     - Non-terminating tests neither pass nor fail.

2. **`#[ignore]` (`attributes.testing.ignore`)**:
   - Instructs the test harness to skip executing the annotated test by default while **still compiling** the function in test mode (preserving type-checking and borrow-checking coverage).
   - Accepts two syntactic forms:
     - `MetaWord`: `#[ignore]`
     - `MetaNameValueStr`: `#[ignore = "not yet implemented"]` (records an explicit skip reason displayed by the harness).
   - Operators and CI pipelines can force execution of ignored tests via `--include-ignored` (or run only ignored tests via `--ignored`).
   - Allowed position: only functions annotated with `#[test]`. `rustc` currently ignores placement elsewhere and emits a lint (reserved to become a hard error). Only the first `#[ignore]` takes effect; duplicates are linted.

3. **`#[should_panic]` (`attributes.testing.should_panic`)**:
   - Inverts test outcome so the test passes **only** if the annotated function panics.
   - Accepts three syntactic forms:
     - `MetaWord`: `#[should_panic]` (passes on any panic).
     - `MetaNameValueStr`: `#[should_panic = "some message"]` (the literal string must appear as a substring anywhere within the panic message).
     - `MetaListNameValueStr`: `#[should_panic(expected = "some message")]` (equivalent substring match on the panic message).
   - **Return-type restriction (`attributes.testing.should_panic.return`)**: A function annotated with `#[should_panic]` **must** return `()`; it cannot be combined with `Result<(), E>` or `ExitCode`.
   - Allowed position: only functions annotated with `#[test]`; duplicate `#[should_panic]` attributes trigger a future-compatibility warning and only the first takes effect.

## 2. Design Implications for Spec-Gen and Verification Suites

- **Compile-checked deferred tests**: Prefer `#[ignore = "reason"]` over commenting out tests or gating them behind ad-hoc `#[cfg]` flags so bit-rot in test signatures is caught during `cargo test --no-run`.
- **Precision panic assertions**: Always prefer `#[should_panic(expected = "...")]` over bare `#[should_panic]` so an unintended panic (such as an index out-of-bounds error before the target assertion) cannot produce a false positive.
- **No `Result` + `#[should_panic]` mixing**: Tests validating expected panics must unwrap setup steps explicitly inside a `()`-returning test body rather than using `?` with `Result<(), E>`.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the primary source URL resolves and accurately reflects Section 7.1 of the Rust Reference.
