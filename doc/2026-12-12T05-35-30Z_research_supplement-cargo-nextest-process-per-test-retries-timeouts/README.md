# Track I Supplement (I58-I60): cargo-nextest Process-per-Test Isolation, Retry Backoff & Slow-Test Timeouts

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Developer Experience, Testing, Build Systems & Tooling) -- `I58`, `I59`, `I60`
- **Created**: 2026-12-12T05:35:30Z

## 1. Scope & Motivation

Standard `cargo test` runs each compiled test binary serially and relies on the
binary itself to execute individual tests across threads. A single long-pole test
blocks subsequent binaries, process-global state (environment variables, current
working directory, signal handlers) leaks across tests, and there is no built-in
per-test timeout or structured retry policy. `cargo-nextest` replaces this model
with a two-phase list/run architecture.

## 2. Two-Phase List/Run Model & Process-per-Test Isolation (`I58`)

| Dimension                 | `cargo test`                              | `cargo-nextest`                                                                                      |
| ------------------------- | ----------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| **Execution phases**      | Builds and runs each binary sequentially  | Phase 1: `cargo test --no-run` + list tests; Phase 2: schedule all tests across binaries in parallel |
| **Isolation unit**        | Threads inside one binary process         | Separate OS process per test                                                                         |
| **Long-pole bottlenecks** | A 60s test stalls all subsequent binaries | Scheduler backfills idle workers with tests from other binaries                                      |
| **Result reporting**      | Unstructured binary exit code             | Per-test status, timing, leaky-handle detection, and JUnit XML                                       |

Primary references:

- `cargo-nextest` design ("How it works"): https://nexte.st/docs/design/how-it-works/
- `cargo-nextest` retries and flaky tests: https://nexte.st/docs/features/retries/
- `cargo-nextest` slow tests and timeouts: https://nexte.st/docs/features/slow-tests/

## 3. Retry Backoff, Flaky-Test Policies & Slow-Test Timeouts (`I59`)

Configured in `.config/nextest.toml` (with per-test `[[profile.<name>.overrides]]`
using filtersets such as `test(test_e2e)`):

- **Retries with backoff & jitter**: Supports `backoff = "fixed"` or
  `backoff = "exponential"` with `delay`, `max-delay`, and `jitter = true` (uniform
  random factor in `[0.5 * delay, delay]`) to avoid thundering herds against rate-
  limited dependencies. Note that `--retries` CLI or `NEXTEST_RETRIES` overrides
  per-test retry configs.
- **Flaky-test enforcement**: By default a test passing on retry exits `0` and is
  recorded with `<flakyFailure>` / `<flakyError>` in JUnit XML; passing
  `--flaky-result fail` (or `NEXTEST_FLAKY_RESULT=fail`) fails the CI run while
  still collecting retry telemetry.
- **Slow tests & termination**: `slow-timeout` flags long-running tests, and
  `terminate-after` kills wedged tests cleanly across Unix and Windows without
  needing external `timeout` wrappers.

## 4. CI & Test-Suite Guidelines for ID (`I60`)

1. **Scope Retries Strictly to External/E2E Overrides**: Keep `retries = 0` for
   pure unit tests so logic regressions never hide behind retries; allow bounded
   exponential backoff with jitter only on explicitly tagged E2E/network filters.
2. **Enforce Per-Profile `slow-timeout` and `terminate-after`**: Prevent hung
   async tests from consuming full CI runner timeouts by terminating stuck
   processes after a bounded grace window.
3. **Export JUnit XML on CI Profiles**: Emit JUnit artifacts in CI so flaky tests
   tagged with `<flakyFailure>` are tracked and burned down systematically.
   | Dimension | `cargo test` | `cargo-nextest` |
   | --- | --- | --- |
   | **Execution phases** | Builds and runs each binary sequentially | Phase 1: `cargo test --no-run` + list tests; Phase 2: schedule all tests across binaries in parallel |
   | **Isolation unit** | Threads inside one binary process | Separate OS process per test |
   | **Long-pole bottlenecks** | A 60s test stalls all subsequent binaries | Scheduler backfills idle workers with tests from other binaries |
   | **Result reporting** | Unstructured binary exit code | Per-test status, timing, leaky-handle detection, and JUnit XML |
