# Research Supplement: Rust `#[ignore]` Testing Attribute

- **Batch / Cells**: `21513-b638` (Track D: `D844-D846`)
- **Primary Source**: The Rust Reference, _Testing Attributes -- The `ignore` attribute_ -- https://doc.rust-lang.org/reference/attributes/testing.html
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Syntax Forms

The `#[ignore]` attribute instructs the Rust test harness (`libtest`) not to execute a `#[test]` function during a default test run. It supports two attribute syntax forms:

1. **`MetaWord` form** (no reason string):
   ```rust
   #[test]
   #[ignore]
   fn expensive_integration_test() {
       // ...
   }
   ```
2. **`MetaNameValueStr` form** (explicit reason string):
   ```rust
   #[test]
   #[ignore = "requires live external network fixture"]
   fn external_fixture_test() {
       // ...
   }
   ```

## 2. Normative Rules and Compiler Diagnostics

- **Allowed positions (`attributes.testing.ignore.allowed-positions`)**: `#[ignore]` may ONLY be applied to functions also annotated with `#[test]`. `rustc` currently ignores `#[ignore]` in other positions while emitting a lint (which may become a hard error in future editions/releases).
- **Duplicate attributes (`attributes.testing.ignore.duplicates`)**: Only the **first** `#[ignore]` attribute on a test function takes effect; subsequent duplicates trigger a `rustc` lint and may become a hard error in the future.
- **Compilation behavior (`attributes.testing.ignore.behavior`)**: Ignored tests are **still compiled** when building in test mode (`cargo test` / `rustc --test`), ensuring type-checking and API-drift coverage even while runtime execution is skipped.

## 3. Test Harness Execution Controls

- Default `cargo test` reports ignored tests as `ignored` in the summary without executing their bodies.
- Passing `-- --include-ignored` to the `rustc` test harness forces both regular and ignored tests to run.
- Passing `-- --ignored` runs _only_ the ignored test subset (useful for dedicated slow, hardware-dependent, or nightly CI jobs).

## 4. Verification and Maintenance Checklist

- **Always provide a reason**: Prefer `#[ignore = "<reason or issue ref>"]` over bare `#[ignore]` so skipped tests remain auditable.
- **Keep compiling**: Rely on the compile-in-test-mode guarantee rather than `#[cfg(any())]` when disabling slow or flaky tests so refactors do not silently bit-rot test code.
- **CI hygiene**: Schedule periodic `cargo test -- --ignored` runs (or `--include-ignored`) for long-running suites so ignored tests stay green.
