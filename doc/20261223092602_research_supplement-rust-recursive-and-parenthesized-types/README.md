# Research Supplement: Rust Reference Section 10.1 -- Recursive Types, Parenthesized Types & Type Expressions

- **Batch**: `21513-b577` (`code-producer-seat`)
- **Track / Items**: Track D (`D766-D768`)
- **Primary Source**:
  - The Rust Reference, Section 10.1: Types -- https://doc.rust-lang.org/reference/types.html
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Type Taxonomy and Grammar (`Type` vs. `TypeNoBounds`)

Every variable, item, and value in Rust has a type defining how its memory is interpreted and which operations apply (`[type.intro]`). The Reference distinguishes built-in types (tightly integrated into the compiler in ways user-defined types cannot emulate) from user-defined nominal types (`struct`, `enum`, `union`).

In the type-expression grammar, `Type` accepts `TypeNoBounds`, `ImplTraitType`, and `TraitObjectType`, whereas `TypeNoBounds` restricts positions where `+` trait-bound syntax would be ambiguous, permitting: `ParenthesizedType`, `ImplTraitTypeOneBound`, `TraitObjectTypeOneBound`, `TypePath`, `TupleType`, `NeverType`, `RawPointerType`, `ReferenceType`, `ArrayType`, `SliceType`, `InferredType`, `QualifiedPathInType`, `BareFunctionType`, and `MacroInvocation`.

## 2. Parenthesized Types for Bound Disambiguation

In `[type.name.parenthesized.intro]`, Rust allows wrapping a type expression in parentheses `(T)` to resolve syntactic ambiguity -- notably when combining reference or pointer types with `+` trait/lifetime bounds (e.g., `&(dyn Trait + 'a)` vs. `&dyn Trait + 'a`), making the scope of the `+` operator unambiguous without introducing a 1-tuple `(T,)`.

## 3. Recursive Types and Well-Formedness Constraints

Nominal types -- structs, enumerations, and unions -- may be recursive (`[type.recursive.constraint]`): a field or variant may refer directly or indirectly to the enclosing nominal type. Two strict well-formedness rules govern recursion:

1. **Nominal Type Requirement**: Every recursive cycle MUST pass through a nominal type (`struct`, `enum`, or `union`), never solely through structural types or type aliases (for example, `type Rec = &'static [Rec]` is rejected).
2. **Finite Size Requirement**: The size of a recursive type MUST be finite -- meaning recursive edges must be broken by pointer indirection (references, raw pointers, `Box<T>`, etc.) rather than direct by-value containment.

## 4. Type-System & Parser Specification Takeaways

1. **Grammar Stratification**: Any spec parser or AST generator for Rust types must model `Type` and `TypeNoBounds` separately to avoid misparsing `+` bounds inside `&` / `*const` / `fn` signatures.
2. **Nominal Cycle Checking**: Type-alias expansion must detect non-nominal recursive cycles early before layout computation, while layout checks enforce pointer indirection along nominal cycles.
3. **1-Tuple vs. Parenthesized Type**: Code generators emitting `(T)` for precedence must never accidentally emit a trailing comma `(T,)`, which changes the semantics from grouping to a single-element tuple.
