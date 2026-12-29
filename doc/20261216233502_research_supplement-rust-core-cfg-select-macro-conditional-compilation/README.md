# Rust `core::cfg_select!` Macro: First-Match Compile-Time Conditional Selection

- **Track / Matrix Cells**: Track D (`D361`-`D363`)
- **Batch**: `21513-b273` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [The Rust Reference -- Conditional Compilation](https://doc.rust-lang.org/beta/reference/conditional-compilation.html)
  - [Rust Core Library -- core::cfg_select!](https://doc.rust-lang.org/core/macro.cfg_select.html)

## 1. Motivation and Semantics

Stabilized in Rust 1.95.0, `core::cfg_select!` brings first-match conditional compilation directly into the Rust standard prelude, eliminating the need for repetitive mutually exclusive `#[cfg(...)]` / `#[cfg(not(...))]` negations or external `cfg-if` macro dependencies.

`cfg_select!` evaluates a sequence of `ConfigurationPredicate => { ... }` arms in order and emits **only the first arm** whose `cfg` predicate evaluates to `true`, stripping all subsequent arms (including an optional trailing `_ => { ... }` fallback arm) before type checking.

## 2. Supported Predicates and Expansion Positions

- **Predicate Grammar**: Supports the full Rust `cfg` predicate grammar: bare options (e.g., `unix`, `test`), key-value options (`target_arch = "x86_64"`, `feature = "std"`), and boolean combinators `all(...)`, `any(...)`, and `not(...)`, plus the unconditional `_` fallback arm.
- **Expansion Contexts**: Valid in item position, statement position, and expression position (with braces required when an arm expands to non-expression syntax or multiple statements).
- **Single-Arm Emission Guarantee**: Because unselected arms are discarded during macro expansion, platform-specific imports, intrinsics, or FFI symbols in inactive branches do not need to type-check on the current target.

## 3. Practical Adoption and MSRV Migration

- **Replacing `cfg-if`**: On toolchains `>= 1.95.0`, migrate `cfg_if::cfg_if!` blocks to `cfg_select!` to remove a build dependency while preserving identical mutually exclusive branch semantics.
- **MSRV Backport Caveat**: Projects targeting older MSRVs (such as Linux kernel Rust on 1.85.0) that emulate `cfg_select!` via `macro_rules!` can match item and statement syntax directly, but require extra braces (`cfg_select! {{ ... }}`) in expression position because `#[cfg]` on bare expressions requires unstable `stmt_expr_attributes`.
