# Research Supplement: `rustc -Z extra-const-ub-checks` Compiler Flag

- **Track / Cells**: Track I (`I835-I837`)
- **Batch**: `21513-b633` (`code-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/extra-const-ub-checks.html
- **Additional Reference**: https://blog.rust-lang.org/2022/09/15/const-eval-safety-rule-revision/

## Overview

`-Z extra-const-ub-checks` is an internal, nightly-only `rustc` compiler flag (no stabilization tracking issue) that enables additional Undefined Behavior (UB) validation checks during Compile-Time Function Evaluation (CTFE) in the Miri-based const evaluator.

## Background and RFC 3016 Semantics

- Under RFC 3016 ("const UB"), `rustc` does not guarantee that all Undefined Behavior during const evaluation is detected, and UB detection may tighten across compiler releases as the CTFE engine evolves.
- A prominent example documented by the Rust Compiler Team (issue `#99923`, Rust 1.64-beta) involved `unsafe` pointer-to-integer transmutes in static initializers (`std::mem::transmute(&())` to `usize`), which previously escaped detection until CTFE interpreter changes began flagging `error[E0080]: could not evaluate static initializer` (`unable to turn pointer into raw bytes`).
- By default, `rustc` omits some expensive Miri-style validity checks during normal const evaluation to keep compile times low, whereas standalone `miri` enables full validation by default (unless `-Zmiri-disable-validation` is passed).

## Operational Role in CI

- The Rust Compiler Team recommends that crates containing `unsafe` blocks in `const` items, `static` initializers, or `const fn` definitions run a nightly CI job with `-Z extra-const-ub-checks`.
- Enabling the flag surfaces latent const-eval UB (such as invalid bit patterns or illegal pointer-to-integer conversions) early, defending against future breakage when CTFE tightens default checks in stable releases.
