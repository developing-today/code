# Rust `#[expect]` Lint Attribute and `unfulfilled_lint_expectations` (RFC 2383)

- **Batch**: `21513-b246` (`code-producer-seat`)
- **Track / Cells**: Track D (`D325`-`D327`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Problem Addressed

In Rust, `#[allow(some_lint)]` silences a lint permanently -- even after the underlying code is refactored and the lint would no longer fire. Over time, stale `#[allow(...)]` attributes accumulate across a codebase and silently mask future regressions when new code in the same scope triggers that lint.

Proposed in **RFC 2383** and stabilized in **Rust 1.81.0**, the `#[expect(...)]` lint attribute behaves like `#[allow(...)]` while asserting that the named lint **must actually be triggered** within its scope.

## 2. Semantics and `unfulfilled_lint_expectations`

```rust
#[expect(unused_mut, reason = "mutated only under cfg(feature = "metrics")")]
let mut counter = 0u64;
```

1. **Fulfilled expectation**: If the named lint fires at least once inside the attributed item, statement, or module, `#[expect(C)]` suppresses `C` cleanly (same suppression effect as `#[allow(C)]`).
2. **Unfulfilled expectation**: If the named lint does **not** fire, the compiler emits the warn-by-default `unfulfilled_lint_expectations` lint pointing directly at the stale `#[expect(...)]` attribute so developers can remove it.
3. **Multiple lints in one attribute**: In `#[expect(unused_mut, unused_variables)]`, each listed lint is tracked independently; if `unused_mut` fires but `unused_variables` does not, `unfulfilled_lint_expectations` warns specifically about `unused_variables`.
4. **Lint reasons**: Pairs naturally with `reason = "..."` (also stabilized in Rust 1.81) to document why the suppression exists and surface that rationale when the expectation becomes unfulfilled.

## 3. Tool Lints and CI Enforcement

- **Tool lint activation**: Tool lints (such as `#[expect(clippy::too_many_arguments)]`) are checked only when the associated tool (`cargo clippy`) is active. Under plain `cargo check`, `rustc` ignores Clippy lint expectations rather than flagging them as unfulfilled.
- **CI hygiene pattern**: Upgrading `#[allow(...)]` to `#[expect(...)]` (and optionally denying `unfulfilled_lint_expectations` in CI via `-D unfulfilled_lint_expectations` or `[lints.rust]`) guarantees that temporary lint suppressions are automatically cleaned up as soon as the workaround is no longer needed.

## 4. Sources

- The Rust Reference -- Diagnostic Attributes (`The #[expect] attribute`): https://doc.rust-lang.org/reference/attributes/diagnostics.html
- Rust Release Notes (1.81.0 -- Stabilize `#[expect]` for lints, RFC 2383): https://doc.rust-lang.org/releases.html
- Ferrocene Language Specification Changelog (1.81.0): https://rust-lang.github.io/fls/changelog.html
