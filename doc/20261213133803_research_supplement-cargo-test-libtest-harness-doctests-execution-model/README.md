# Research Supplement: `cargo test` -- `libtest` Argument Splitting, `harness = false` & Doctests

- **Batch**: `21513-b112` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I145`-`I147`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes how `cargo test` compiles and executes unit tests, integration test targets, custom test harnesses, and `rustdoc` documentation tests from [`cargo test` -- The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-test.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Cargo vs `libtest` Argument Boundary (`--`)

`cargo test [options] [testname] [-- test-options]` splits options at `--`:

- Flags **before** `--` are interpreted by Cargo (target selection, features, profiles).
- `TESTNAME` and all flags **after** `--` are forwarded to the compiled test binary (`libtest`, `rustc`'s built-in test framework), e.g., `cargo test foo -- --test-threads 3` filters for tests containing `foo` and caps concurrency to 3 threads.

### 2.2 Multi-Target Execution & `harness = false`

- **Target Binaries**: `rustc --test` links each test target with `libtest`, running `#[test]` functions across multiple threads inside that binary (and running `#[bench]` functions for a single verification iteration).
- **Serial Across Binaries**: When a package has multiple test targets (for example, `lib` unit tests plus multiple `tests/*.rs` integration binaries), each compiles to its own executable and Cargo executes those binaries **serially**.
- **Custom Harnesses (`harness = false`)**: Setting `harness = false` on a `[[test]]` or `[[bench]]` target in `Cargo.toml` disables `libtest` so the target supplies its own `fn main()` test runner.

### 2.3 Documentation Tests (`rustdoc`)

- By default, `cargo test` invokes `rustdoc` to extract code samples from library documentation comments, compile each doctest block into a standalone executable with `rustc`, and run them in parallel across separate processes.

## 3. Architecture & Operational Guardrails

| Hazard                                                    | Root Cause                                                                                             | Guardrail                                                                                                                                         |
| --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Flaky shared-state tests under default parallel execution | `libtest` executes `#[test]` functions concurrently across threads within each binary                  | Eliminate global mutable state (or isolate temp dirs/ports per test); reserve `-- --test-threads 1` only for unavoidable process-global resources |
| Slow compile/link overhead from many `tests/*.rs` files   | Every top-level file in `tests/` compiles and links as a separate integration binary executed serially | Group related integration tests into a single `tests/integration/main.rs` module tree                                                             |
| Unrecognized flag errors when passing `libtest` options   | Passing `--nocapture` or `--test-threads` before `--` so Cargo tries to parse them                     | Always place `libtest` flags strictly after `--`                                                                                                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`cargo test` -- The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-test.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Flaky shared-state tests under default parallel execution | `libtest` executes `#[test]` functions concurrently across threads within each binary | Eliminate global mutable state (or isolate temp dirs/ports per test); reserve `-- --test-threads 1` only for unavoidable process-global resources |
  | Slow compile/link overhead from many `tests/*.rs` files | Every top-level file in `tests/` compiles and links as a separate integration binary executed serially | Group related integration tests into a single `tests/integration/main.rs` module tree |
  | Unrecognized flag errors when passing `libtest` options | Passing `--nocapture` or `--test-threads` before `--` so Cargo tries to parse them | Always place `libtest` flags strictly after `--` |
