# Rust Reference: Attributes (Inner, Outer, Active, and Inert)

Refs #21513, #18437, #20785

## Primary Source

- [The Rust Reference: Attributes](https://doc.rust-lang.org/reference/attributes.html)

## Syntax: Inner vs. Outer Attributes

Rust attributes attach general free-form metadata to crates, modules, items, statements, expressions, and fields using two syntactic forms:

- **Inner attributes (`InnerAttribute`)**: `#![Attr]` -- apply to the enclosing item, module, block, or crate (for example, crate-level lints or feature declarations at the top of `lib.rs` or `main.rs`).
- **Outer attributes (`OuterAttribute`)**: `#[Attr]` -- apply to the item, statement, or expression immediately following the attribute.

## Active vs. Inert Attributes

Every attribute in Rust is classified as either **active** or **inert**:

- **Active attributes**: Transform or remove the item they are attached to during macro expansion / attribute processing. Examples include `#[cfg(...)]`, `#[cfg_attr(...)]`, and procedural attribute macros (`#[proc_macro_attribute]`). Once processed, active attributes are removed from the expanded item.
- **Inert attributes**: Remain attached to the item after expansion without rewriting its AST structure, carrying metadata consumed later by the compiler, linter, or tooling (for example, `#[inline]`, `#[deprecated]`, `#[must_use]`, `#[allow(...)]`, and `#[derive(...)]` helper attributes).

## Ordering & Tooling Implications

- Because active attributes execute during macro expansion, their order relative to other active attributes (such as `#[cfg_attr]` wrapping a procedural macro or another attribute) directly affects whether downstream attributes or items are even seen by the compiler.
- Tool attributes (scoped by path, e.g., `#[clippy::...]` or `#[rustfmt::...]`) are inert attributes ignored by `rustc` itself unless recognized by the named external tool.
