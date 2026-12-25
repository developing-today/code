# Research Supplement: Rust Reference - Raw Identifiers

- **Batch / Track**: `21513-b516` / Track D (`D685-D687`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: The Rust Reference, "Identifiers - Raw identifiers", https://doc.rust-lang.org/reference/identifiers.html#raw-identifiers

## 1. Lexical Syntax

A raw identifier prefixes a normal identifier or keyword with `r#`:

```text
RAW_IDENTIFIER : r# IDENTIFIER_OR_KEYWORD (except crate, self, super, Self)
```

- Any strict, reserved, or weak keyword (such as `match`, `type`, `async`, `await`, `try`, `fn`, `gen`) can be written as a raw identifier (`r#match`, `r#type`, `r#async`, `r#try`).
- `_` is not an identifier and cannot be written as `r#_`.
- Four path keywords are explicitly forbidden as raw identifiers: `r#crate`, `r#self`, `r#super`, and `r#Self`.

## 2. Motivation and Use Cases

1. **Cross-Edition Interoperability**: When a newer Rust edition promotes an identifier to a strict keyword (for example, `async`, `await`, `dyn`, and `try` in Rust 2018, or `gen` in Rust 2024), callers in the newer edition can still reference items exported under those names from crates compiled on an older edition (e.g., `old_crate::r#try()`).
2. **FFI and Schema Bindings**: Bindings generated from C/C++, Protocol Buffers, OpenAPI, or JSON schemas can preserve field and method names like `r#type` or `r#in` without renaming every colliding symbol.

## 3. Resolution and Macro Semantics

- **Symbol Equivalence**: The `r#` prefix is purely lexical. `r#foo` and `foo` resolve to the exact same identifier symbol in all namespaces (types, values, modules, struct fields, and labels/lifetimes via `'r#...` in Rust 2021+).
- **Macro Matching (`macro_rules!`)**: A raw identifier matches an `:ident` metavariable in `macro_rules!`, and retains its rawness when interpolated into output code. However, literal token matching in a macro pattern distinguishes `r#foo` from `foo`.
- **Linting**: `rustc` emits the `non_ascii_idents` / style lints as usual, and `clippy` flags unnecessary raw identifiers (`clippy::needless_raw_string_hashes` / unused `r#` on non-keywords when not needed for edition compatibility).
