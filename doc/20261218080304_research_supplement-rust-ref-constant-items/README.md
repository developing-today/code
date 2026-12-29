# The Rust Reference -- Constant Items

- **Track / Cells**: Track D (`D448`, `D449`, `D450`)
- **Primary Sources**:
  - The Rust Reference, _Constant items_: https://doc.rust-lang.org/reference/items/constant-items.html
  - The Rust Reference, _Associated items (Associated constants)_: https://doc.rust-lang.org/reference/items/associated-items.html
  - The Rust Reference, _Block expressions (Const blocks)_: https://doc.rust-lang.org/reference/expressions/block-expr.html

## Semantics & Syntax

A **constant item** (`const IDENT: Type = expr;`) defines a compile-time constant value in the value namespace. Unlike `static` items, constant items do not have a guaranteed fixed memory address; each reference to a constant item logically produces a copy of its value (effectively inlined at use sites).

### 1. Type Annotation, Lifetimes, and Evaluation

- **Explicit type required**: Free constant items and associated constants must always declare an explicit type; type inference is not performed on the item signature.
- **No runtime initialization**: The initializer expression must be a valid **constant expression** evaluated at compile time.
- **No fixed address & interior mutability**: Because constant values may be duplicated or materialized into temporaries at each use site, taking references to a `const` item does not guarantee pointer equality across uses. Constants with interior mutability (e.g., `Cell`, `AtomicUsize`) are therefore prone to surprising behavior (modifying a temporary rather than shared state) and are linted against (`declare_interior_mutable_const` / `borrow_interior_mutable_const`).
- **Destructors**: Constants themselves are never dropped as items, though temporary values created when a constant is used in an expression follow normal temporary drop rules.

### 2. Unnamed Constants (`const _: Type = expr;`)

- A constant item may use `_` instead of an identifier (`const _: () = assert!(...);`).
- Unlike named constants, **multiple unnamed constants may be declared in the same scope** without name collisions.
- Unnamed constants are still type-checked and evaluated at compile time, making them the idiomatic mechanism for compile-time assertions, trait-bound checks, and macro-generated static invariants without polluting the module namespace.

### 3. Associated Constants & Inline `const { ... }` Blocks

- **Associated constants**: Traits may declare associated constants (`const ID: i32;`) with optional default values, and `impl` blocks define them for concrete or generic types. Associated constant definitions undergo constant evaluation only when referenced (and after monomorphization when generic parameters are involved).
- **Const blocks (`const { ... }`)**: Inline const blocks evaluate at compile time without declaring a named item, support type inference, and can reference generic parameters from the enclosing function or impl scope (unlike free `const` items inside generic functions).
  - The Rust Reference, _Constant items_: https://doc.rust-lang.org/reference/items/constant-items.html
  - The Rust Reference, _Associated items (Associated constants)_: https://doc.rust-lang.org/reference/items/associated-items.html
  - The Rust Reference, _Block expressions (Const blocks)_: https://doc.rust-lang.org/reference/expressions/block-expr.html
