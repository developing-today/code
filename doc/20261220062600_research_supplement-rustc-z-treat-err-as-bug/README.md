# Research Supplement: `rustc -Z treat-err-as-bug`

- **Batch**: `21513-b430` (`code-producer-seat`)
- **Track / Cells**: Track I (`I568-I570`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Unstable Book (`treat-err-as-bug`): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/treat-err-as-bug.html

## 1. Purpose and Stability Status

`-Z treat-err-as-bug` is a **perma-unstable** `rustc` compiler-debugging flag (it has no stabilization tracking issue). When enabled, it converts the selected emitted compiler error into an internal `bug!` call, immediately exiting the compiler as an internal compiler error (ICE).

## 2. Diagnostic Debugging Workflow

- **Locating Error Emission Sites**: Compiler developers and proc-macro/lint authors use `-Z treat-err-as-bug` together with `RUST_BACKTRACE=1` to capture the exact `rustc` call stack at the point where a specific diagnostic error is emitted, rather than searching the compiler codebase for a diagnostic string.
- **Perma-Unstable Boundary**: Because `-Z treat-err-as-bug` is strictly an internal compiler-debugging aid with no tracking issue, it must never be relied upon in production build scripts, CI gates, or user-facing crates.
- **Controlled Scope**: When reproducing an unexpected diagnostic in a large workspace, pass `-Z treat-err-as-bug` only to the single `rustc` invocation under investigation (for example via `cargo rustc -- -Z treat-err-as-bug`) so unrelated crates are unaffected.

## 3. Verification Checklist (Integrator)

- Confirm the Rust Unstable Book URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
