# Research Supplement: Rust Reference -- Structs (Named-Field, Tuple, and Unit-Like)

- Track / Cells: Track D (D454-D456)
- Batch: 21513-b343 (`offset-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [Structs - The Rust Reference](https://doc.rust-lang.org/reference/items/structs.html)

## Nominal Struct Forms

Rust's `struct` keyword declares nominal product types in three syntactic forms:

1. **Named-field structs (`struct Name { field: Type, ... }`)**:
   - Define a nominal type in the type namespace whose fields are accessed by identifier.
   - Individual fields carry their own visibility modifiers (private to the defining module by default), allowing encapsulation invariants while exposing the struct type itself.
2. **Tuple structs (`struct Name(Type, ...);`)**:
   - Define a nominal tuple type whose fields are indexed positionally (`0`, `1`, ...).
   - In addition to defining the type in the type namespace, a tuple struct defines a constructor function with the same identifier in the value namespace (subject to field visibility).
3. **Unit-like structs (`struct Name;`)**:
   - Define a nominal struct with zero fields (zero-sized type).
   - Define both the type in the type namespace and a constant value constructor of the same name in the value namespace, commonly used as marker types, phantom tags, or trait-implementing zero-sized handles.

## Design Implications

- Because tuple structs and unit-like structs occupy both the type and value namespaces while named-field structs occupy only the type namespace, switching between forms can affect downstream value-namespace imports and pattern-matching syntax.
- Newtype wrappers (`struct Wrapper(Inner);`) leverage tuple structs' nominal identity to enforce type-level invariants and implement foreign traits without runtime representation overhead (especially when combined with `#[repr(transparent)]`).

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `62e56de6369d992b701800d5f8236aa4639dd336`.
