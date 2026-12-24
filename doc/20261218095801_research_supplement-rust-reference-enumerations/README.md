# Research Supplement: Rust Reference -- Enumerations, Discriminants, and Representation

- Track / Cells: Track D (D451-D453)
- Batch: 21513-b341 (`offset-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [Enumerations - The Rust Reference](https://doc.rust-lang.org/reference/items/enumerations.html)

## Scope and Definition

An `enum` declaration defines a nominal enumerated type in the type namespace of the enclosing module or block together with a set of variant constructors (unit, tuple, and struct variants) used for constructing and pattern-matching values.

## Discriminant Assignment and Types

- Every enum instance carries a logical **discriminant** integer identifying its active variant.
- **Default discriminant type**: Enumerations without a primitive representation have discriminants of type `isize`.
- **Primitive representation**: Enumerations with a primitive representation (such as `#[repr(u8)]`, `#[repr(i32)]`, or `#[repr(C, u8)]`) have discriminants of the exact primitive integer type named by the representation.
- **Explicit discriminants** (`Variant = ConstExpr`) are permitted in two cases:
  1. The enumeration is **unit-only** (no tuple or struct variants).
  2. The enumeration specifies a **primitive representation** (which allows explicit discriminants on data-carrying variants as well).
- **Implicit discriminants**: If the first variant has no explicit discriminant, it receives `0`. Every subsequent variant without an explicit discriminant receives one greater than the immediately preceding variant.

## Compile-Time Restrictions

- **No collisions**: Two variants in the same enum cannot resolve to the same discriminant value.
- **No overflow**: Implicitly incrementing past the maximum value of the discriminant type (for example, `255` on `#[repr(u8)]`) is a compile-time error.
- **No generic parameters**: Explicit discriminant constant expressions cannot reference lifetime, type, or const generic parameters of the enclosing enum.

## Accessing Discriminants

- **Opaque comparison (`std::mem::discriminant`)**: Works on any enum value and returns an opaque `Discriminant<T>` suitable for equality comparison, without exposing the numeric value.
- **Numeric `as` casting**: Permitted directly on unit-only enums, and on field-less enums (whose tuple/struct variants have zero fields) provided they either have no explicit discriminants or only assign explicit discriminants to unit variants.
- **Pointer casting**: For enums with a primitive representation (`#[repr(uN)]` / `#[repr(iN)]`), the discriminant is guaranteed to reside at the start of the layout as the primitive representation type, enabling defined raw pointer reads of the discriminant value even when variants carry fields.

## Zero-Variant Enums and Visibility

- Enumerations with zero variants (`enum Void {}`) are uninhabited types that cannot be instantiated.
- Enum variants inherit the visibility of their enclosing `enum` item and cannot carry individual visibility modifiers.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `a2a2cd7dbc279ba991d9318d1f9cb096dccc3100`.
