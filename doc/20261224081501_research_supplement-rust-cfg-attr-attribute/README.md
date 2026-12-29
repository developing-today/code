# Rust `cfg_attr` Conditional Attribute Semantics

- **Track / Cells**: Track D (`D823-D825`)
- **Batch**: `21513-b623`
- **Primary Sources**:
  - [Attributes -- The Rust Reference](https://doc.rust-lang.org/reference/attributes.html)
  - [Attribute `cfg_attr` -- Rust Standard Library Docs](https://doc.rust-lang.org/nightly/std/attribute.cfg_attr.html)

## Overview

The built-in `cfg_attr` attribute conditionally applies one or more attributes to an item, expression, or statement when a configuration predicate evaluates to true. Unlike inert attributes that remain attached to an AST node, `cfg` and `cfg_attr` are **active** built-in attributes: during attribute processing, they remove themselves from the annotated form and, when the predicate holds, expand into the listed inner attributes.

## Syntax and Predicate Composition

```rust
#[cfg_attr(feature = "debug_impls", derive(Debug))]
struct Example;

#[cfg_attr(
    all(feature = "system", feature = "disk"),
    doc = "Included only when both system and disk features are enabled.",
)]
mod my_module {}
```

- **First argument**: A configuration predicate supporting `all(...)` (logical AND), `any(...)` (logical OR), and `not(...)` (logical negation), alongside key/key-value predicates such as `feature = "..."` or `target_os = "..."`.
- **Remaining arguments**: Zero or more comma-separated attributes applied in order if the predicate evaluates to true. If the predicate evaluates to false, none of the listed attributes are emitted, while the annotated item itself remains compiled (unlike `#[cfg(...)]`, which strips the item).
- **Inner vs. outer forms**: Supports both outer (`#[cfg_attr(...)]`) and inner (`#![cfg_attr(...)]`) attribute placement depending on the enclosing item or crate root.

## Processing Semantics and Edge Cases

1. **Active attribute expansion**: Because `cfg_attr` is active, nested `cfg_attr` forms (e.g., `#[cfg_attr(p1, cfg_attr(p2, attr))]`) expand iteratively during macro/attribute expansion before inert attributes are inspected by later compiler passes.
2. **Unsafe attributes**: Attributes that carry safety obligations not checked by the compiler (such as `no_mangle`) use the `unsafe(...)` wrapper form (`#[unsafe(no_mangle)]`), which can be placed inside `cfg_attr` when conditionalizing unsafe linkage attributes.
3. **Tool attributes**: External tool attributes (e.g., `clippy::...` or `rustfmt::...`) reside in tool prelude namespaces and can be conditionally gated via `cfg_attr` without triggering unknown-attribute errors when guarded by an appropriate predicate.

## Relevance to `developing-today/code`

Documents exact active-attribute expansion and predicate-composition rules for conditional derives, lints, documentation attributes, and target-gated metadata across Rust workspace crates.
