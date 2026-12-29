# Rust Unstable Book: `-Z next-solver-overflow-fcw-limit`

- **Primary Source**: [The Rust Unstable Book -- `next_solver_overflow_fcw_limit`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/next-solver-overflow-fcw-limit.html), [`rustc_session::config::dbopts::next_solver_overflow_fcw_limit`](https://doc.rust-lang.org/beta/nightly-rustc/rustc_session/config/dbopts/fn.next_solver_overflow_fcw_limit.html), and [`rustc_middle::ty::context::TyCtxt`](https://doc.rust-lang.org/beta/nightly-rustc/rustc_middle/ty/context/struct.TyCtxt.html)
- **Batch / Track**: `21513-b619` / Track I (`I817-I819`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Purpose

The unstable compiler option `-Z next-solver-overflow-fcw-limit=<N>` (exposed internally as `rustc_session::config::dbopts::next_solver_overflow_fcw_limit` and queried via `TyCtxt::next_solver_overflow_fcw_limit(self) -> Option<usize>`) sets the depth limit for displaying the overflow **future-compatibility warning (FCW)** evaluation chain when diagnosing trait-solver recursion overflows under Rust's next-generation trait solver (`-Z next-solver`).

## 2. Diagnostic Bounding Semantics

1. **Effective Depth Cap**: As documented in the Rust Unstable Book, the compiler computes the displayed chain depth using `min(this, ...)` so an explicit `-Z next-solver-overflow-fcw-limit` value caps overly long recursive obligation chains while respecting the solver's underlying overflow bound.
2. **Targeted Debugging**: When migrating crates or auditing crater regressions for the next-generation trait solver, deep cyclic or recursive trait obligations can produce massive FCW diagnostic traces. Adjusting `-Z next-solver-overflow-fcw-limit` lets compiler developers and crate maintainers shorten noisy traces during triage or expand them when locating the root recursive obligation.
3. **Nightly-Only Stability**: Like all `-Z` flags in `rustc_session::config::dbopts`, this option requires a nightly toolchain and carries no stability guarantee; it is intended for diagnostics tuning and solver-migration testing rather than production build scripts.

## 3. Specification and Workflow Takeaways

- **Diagnostic Ergonomics Without Changing Semantics**: Bounding the displayed FCW chain trims diagnostic output volume without altering trait-solving soundness or the underlying `#![recursion_limit]` evaluation budget.
- **Pairing with `-Z next-solver`**: Use alongside `-Z next-solver` when reproducing or minimizing trait-solver overflow FCWs in nightly test harnesses.
