# Research Supplement: The Rust Reference -- Paths

- **Track / Cells**: Track D (`D604-D606`)
- **Batch**: `21513-b455` (`offset-producer-seat`)
- **Primary Source**: The Rust Reference, "Paths" ([doc.rust-lang.org/reference/paths.html](https://doc.rust-lang.org/reference/paths.html))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Path Forms and Grammar Categories

In Rust, a **path** is a sequence of one or more path segments separated by `::` tokens, used to name items, values, types, macros, and attributes. The Rust Reference distinguishes four syntactic categories:

1. **Simple paths (`SimplePath`)**:
   - Consist of identifier or keyword segments (`super`, `self`, `crate`, `$crate`) without generic arguments.
   - Used in visibility markers (`pub(in super)`), attributes, macro invocations, and `use` declarations.
2. **Paths in expressions (`PathInExpression`)**:
   - Allow generic arguments on segments using the turbofish syntax (`:: < ... >`) to avoid parsing ambiguity with `<` comparison operators.
   - Generic argument ordering is constrained: lifetime arguments first, then type arguments, then const arguments, then equality/bound constraints.
   - Const generic arguments must be surrounded by braces (`{ ... }`) unless they are a literal, an inferred const (`_`), or a single-segment path (`C`); an inferred const `_` may not be surrounded by braces.
3. **Paths in types (`TypePath`)**:
   - Allow generic arguments directly after a segment without requiring `::` (though `::` is still permitted) because `<` is unambiguous in type position, and also support parenthesized `Fn`-trait argument syntax `(TypeList?) -> TypeNoBounds?`.
4. **Qualified paths (`QualifiedPathInExpression` / `QualifiedPathInType`)**:
   - Begin with `<Type as Trait>::segment` (or `<Type>::segment`) to disambiguate associated items across trait implementations or specify canonical item paths.

## 2. Path Qualifiers and Resolution Anchors

- **`::` leading separator**: Resolves from the external prelude (Rust 2018+) rather than the local crate root.
- **`crate`**: Resolves relative to the root module of the current crate.
- **`self`**: As a leading segment, resolves relative to the current module; as the final segment in a `use` tree (`use std::io::{self, Write};`), refers to the entity named by the preceding segment (module, enum, or trait).
- **`super`**: Resolves relative to the parent module and may be repeated (`super::super::foo()`) to walk up ancestor modules.
- **`Self`**: Refers to the implementing type or trait within `impl` blocks, traits, and type definitions, scoping similarly to a generic parameter.
- **`$crate`**: Valid only inside `macro_rules!` transcribers as the first segment (without a leading `::`), expanding to the crate root where the macro was _defined_ regardless of the call site's crate.

## 3. Canonical Paths

- Every module-scoped item has a **canonical path** rooted at its crate, uniquely identifying it within a crate graph.
- Certain constructs explicitly **do not** have canonical paths: `impl` blocks themselves, `use` declarations, items defined inside block expressions, items inside modules without canonical paths, and associated items on implementations referencing types or bounds without canonical paths.
- For trait implementations, the canonical path of an associated item is written `<ImplementingTypeCanonicalPath as TraitCanonicalPath>::item`.

## 4. Verification Checklist for Integrator Review

- Verify that `https://doc.rust-lang.org/reference/paths.html` resolves to the current Rust Reference "Paths" chapter.
- Confirm rules on `SimplePath`, `PathInExpression` argument order, const-generic bracing (`_` vs `{ expr }`), `$crate` hygiene, and canonical-path exclusions match the Reference.
