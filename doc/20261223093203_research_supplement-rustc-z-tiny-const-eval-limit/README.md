# Rust Compiler `-Z tiny-const-eval-limit` Research Supplement

- Story: `developing-today/code#21513` (Track I, cells `I781-I783`; parent `#18437`, epic `#20785`)
- Primary Source: The Rust Unstable Book, `tiny-const-eval-limit` (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/tiny-const-eval-limit.html`)
- Supporting Reference: The Rustc Book, `long_running_const_eval` lint (`https://doc.rust-lang.org/rustc/lints/listing/deny-by-default.html#long-running-const-eval`)

## 1. Purpose and Mechanism

`-Z tiny-const-eval-limit` is a nightly-only `rustc` testing and debugging flag that dramatically lowers the internal step-count threshold (`const_eval_limit`) used by Rust's Compile-Time Function Evaluator (CTFE / Miri engine) before triggering the deny-by-default `long_running_const_eval` lint.

In normal builds, `rustc` allows a very large default step budget (on the order of millions of MIR interpreter steps) before warning/erroring that a `const` or `static` evaluation appears to be stuck in an infinite or excessively long loop. While that high default avoids false positives on legitimate compile-time lookup table generation, it makes compiler UI tests and user-level regression tests for runaway `const fn` logic slow (taking seconds per test case).

Passing `-Z tiny-const-eval-limit` shrinks that threshold to a small constant (typically `20` steps in `rustc_const_eval`), allowing `rustc` to fire `long_running_const_eval` almost instantaneously.

## 2. Invocation and Scope

```bash
rustc +nightly -Z tiny-const-eval-limit src/lib.rs
```

Or via Cargo for a targeted crate test:

```bash
cargo +nightly rustc -p my-const-crate -- -Z tiny-const-eval-limit
```

Key behavioral details:

- **Lint-Driven Termination**: Rather than being a hard unrecoverable ICE, the threshold triggers the `long_running_const_eval` lint (deny-by-default). Code that intentionally performs heavy compile-time computation can override it with `#[allow(long_running_const_eval)]`, though `-Z tiny-const-eval-limit` is strictly a diagnostic/test flag and is not intended for production builds.
- **Applies to CTFE, Not Runtime**: Only compile-time MIR interpretation (`const`, `static`, array length expressions, const generics) is affected; generated runtime machine code is completely unchanged.

## 3. Practical Use Cases

1. **Fast Negative Tests for Compile-Time Bounds**: Verify that a buggy `const fn` loop fails compilation promptly in CI without burning CPU seconds waiting for the default multi-million-step budget.
2. **Audit of `const fn` Complexity**: Running `cargo +nightly check` with `-Z tiny-const-eval-limit` immediately flags every `const` initializer in a crate that executes non-trivial loops at compile time, helping identify hidden build-time latency hotspots in generated tables or proc-macro outputs.

## 4. Relevance to `developing-today/code`

As `developing-today/code` Rust crates adopt more `const fn` parsing, hashing, and lookup-table generation, `-Z tiny-const-eval-limit` offers a lightweight nightly diagnostic to catch accidentally unbounded `const` loops early and keep compile-time evaluation budgets predictable.
