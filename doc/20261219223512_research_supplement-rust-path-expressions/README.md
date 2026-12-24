# Research Supplement: Rust Path Expressions (D550-D552)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track D (`D550-D552`)
- **Primary Sources**:
  - [Path expressions - The Rust Reference](https://doc.rust-lang.org/reference/expressions/path-expr.html)
  - [Paths - The Rust Reference](https://doc.rust-lang.org/reference/paths.html)

## Overview

In Rust, a `PathExpression` (`PathInExpression | QualifiedPathInExpression`) is a path evaluated in expression context, resolving either to a local variable or to an item (`expr.path.intro`). Its classification as a place expression or value expression governs borrowing, assignment, and drop-scope behavior across the language.

## Core Semantic Rules

1. **Place vs. Value Expression Classification (`expr.path.place`)**:
   - Path expressions that resolve to local variables or `static` variables are **place expressions** (representing a memory location that may be borrowed, moved from, or assigned to if mutable).
   - Path expressions resolving to any other item -- such as functions, `const` items, tuple struct constructors, or unit enum variants -- are **value expressions**; using them in a place context materializes a temporary (unless promoted to a static).
2. **Unsafe Static Access (`expr.path.safety`)**:
   - Evaluating a path expression that resolves to a `static mut` variable requires an `unsafe` block due to potential data races and aliasing hazards.
3. **Generic Arguments and Turbofish (`paths.expr.turbofish`, `paths.expr.argument-order`)**:
   - In `PathInExpression`, generic arguments require the `::` turbofish separator before `<` to disambiguate from the less-than operator (`<`), whereas `QualifiedPathInExpression` (`<Type as Trait>::item`) disambiguates associated items without ambiguity in the type position.
   - Generic arguments must follow the strict order: lifetime arguments, then type arguments, then const arguments, then equality constraints.
   - Const generic arguments in expressions must be enclosed in braces `{ ... }` unless they are a literal, an inferred const (`_`, which must not be braced), or a single-segment path.

## Relevance to `developing-today/code`

- **Zero-Allocation Constant vs. Static Semantics**: Distinguishing value-expression `const` paths from place-expression `static` paths clarifies when inline copies occur versus shared static addresses in `pkgs/id` tables and codecs.
- **Macro Hygiene (`$crate`) and Qualified Paths**: Using `<T as Trait>::method` qualified path expressions and `$crate` leading segments in macro expansions prevents name-shadowing bugs across workspace crates.

## References

- The Rust Reference, "Path expressions": https://doc.rust-lang.org/reference/expressions/path-expr.html
- The Rust Reference, "Paths": https://doc.rust-lang.org/reference/paths.html
