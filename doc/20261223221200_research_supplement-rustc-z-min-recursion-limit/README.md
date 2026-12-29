# Rust Compiler Unstable Flag: `-Z min-recursion-limit`

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track I (`I796-I798`)
- **Batch**: `21513-b603` (`code-producer-seat`)

## 1. Flag Purpose & Effective Limit Calculation

The unstable `rustc` compiler flag `-Z min-recursion-limit=<N>` establishes a lower bound on the compiler's recursion limit for operations governed by `#![recursion_limit = "..."]` (such as macro expansion, trait evaluation, and auto-deref recursion).

Rather than unconditionally overriding higher crate-specified limits, `rustc` computes the effective recursion limit as:

```text
effective_limit = max(min_recursion_limit, crate_recursion_limit)
```

## 2. Operational & Build-System Use Cases

1. **Workspace-Wide Floor Without Source Edits**: Allows CI pipelines, build systems, or downstream toolchains to raise the recursion floor across third-party dependency crates via `RUSTFLAGS` without patching `#![recursion_limit]` attributes in upstream source files.
2. **Non-Destructive Interaction with Explicit Crate Attributes**: Crates that already declare a larger `#![recursion_limit]` than the `-Z min-recursion-limit` floor retain their higher limit, preventing unintended compilation regressions when applying a uniform workspace flag.

## 3. Primary References

- The Rust Unstable Book (`min-recursion-limit`): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/min-recursion-limit.html
