# Research Supplement: Rust Type Aliases and Associated Types (D553-D555)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track D (`D553-D555`)
- **Primary Sources**:
  - [Type aliases - The Rust Reference](https://doc.rust-lang.org/reference/items/type-aliases.html)
  - [Associated items - The Rust Reference](https://doc.rust-lang.org/reference/items/associated-items.html)

## Overview

In Rust, a `TypeAlias` (`items.type`) introduces an alias name for an existing type rather than creating a distinct nominal type. The same `TypeAlias` grammar production appears both at module scope and inside traits and trait implementations as **associated types** (`items.associated.type`), forming a cornerstone of Rust's trait abstraction system.

## Key Language Rules

1. **Type Aliases vs. Nominal Newtypes (`items.type`)**:
   - A module-level `type Alias = Example;` is transparent to the type checker: `Alias` and `Example` are interchangeable everywhere in the type namespace, and enum variants can be referenced through an enum type alias (for example, `TypeAlias::MyVariant`).
2. **Associated Type Declarations vs. Definitions (`items.associated.type`)**:
   - Associated types can be declared in traits (`type Assoc;`, `type Assoc: Bounds;`, or with generic parameters and `where` clauses) and defined in `impl Trait for Type` blocks (`type Output = Example;`).
   - Associated types cannot be defined in inherent implementations and cannot be given default implementations in stable traits (`items.associated.type.restrictions`).
   - Declarations carry optional trait bounds and an implicit `Sized` bound (relaxable via `?Sized`); definitions supply the concrete `Type` and cannot repeat trait bounds (`items.associated.type.def-restriction`).
3. **Generic Associated Types (GATs) and Qualification**:
   - Associated types may take generic parameters and `where` clauses (`type Assoc<Params>: Bounds where WhereBounds;`), referenced via qualified paths such as `<X as Example>::Output<Y>` when disambiguating bounds on both the associated type and its parameters.

## Relevance to `developing-today/code`

- **Ergonomic Crate APIs (`pkgs/id`)**: Module-level `Result<T>` type aliases simplify error signatures without introducing wrapper overhead, while nominal newtypes remain necessary whenever distinct type-safety invariants (such as validated IDs or canonical encodings) must be enforced by the compiler.
- **Zero-Cost Trait Families**: Using associated types (and GATs) in codec and storage traits avoids proliferation of redundant type parameters on every trait bound.

## References

- The Rust Reference, "Type aliases": https://doc.rust-lang.org/reference/items/type-aliases.html
- The Rust Reference, "Associated items": https://doc.rust-lang.org/reference/items/associated-items.html
