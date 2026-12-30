# Research Supplement: The Rust Reference -- Enumerated Types

- **Primary source**: The Rust Reference, "Enumerated types" (`types/enum.html`) and "Enumerations" (`items/enumerations.html`).
- **Canonical URL**: `https://doc.rust-lang.org/reference/types/enum.html`
- **Track / Batch**: Track D (`D676-D678`) / `21513-b509`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Definition and Variant Forms

An enumerated type (`enum`) in Rust is a nominal algebraic sum type whose value is an instance of exactly one of its declared **variants**. Each variant may take one of three syntactic forms:

1. **Unit-like variant**: Carries no payload fields (e.g., `None`, `Red`).
2. **Tuple variant**: Carries positional fields like a tuple struct (e.g., `Some(T)`, `Rgb(u8, u8, u8)`).
3. **Struct variant**: Carries named fields like a regular struct (e.g., `Move { x: i32, y: i32 }`).

An enum with only unit-like variants is called a **field-less** (or unit-only) enum. An enum with zero variants (`enum Never {}`) is **uninhabited**: no valid value of that type can ever be constructed at runtime, allowing exhaustive empty `match` expressions and dead-code elimination.

## 2. Discriminants and Casting

Every enum variant has an associated **discriminant** integer value:

- By default, the discriminant type is `isize` for field-less enums with explicit discriminants or the smallest integer type sufficient under default `#[repr(Rust)]` layout.
- Implicit discriminants start at `0` for the first variant and increment by `1` from the preceding variant's discriminant.
- Explicit discriminants (`Variant = const_expr`) are permitted on field-less enums and -- since Rust 1.66 -- on enums with fields when a primitive representation (`#[repr(u8)]`, `#[repr(i32)]`, etc.) is specified.
- **Casting (`as`)**: A field-less enum value can be cast to any integer type via `e as usize` (or another integer type), yielding its discriminant value (sign-extended or zero-extended according to the discriminant type). Casting an arbitrary integer _back_ to an enum is not built into `as` because an invalid discriminant would violate Rust's validity invariant (immediate UB).

## 3. Memory Representation and Niche Optimization

Under the default `#[repr(Rust)]` representation, the compiler makes no stability guarantee about tag size, tag placement, or field ordering, enabling two key optimizations:

- **Niche optimization**: For a two-variant enum where one variant is unit-like (or zero-sized) and the other carries a type with invalid bit patterns (a _niche_, such as `&T`, `NonNull<T>`, `NonZeroU32`, `bool`, or `char`), the compiler can store the tag inside an invalid bit pattern of the payload, eliminating the separate discriminant byte(s). Canonical example: `size_of::<Option<&T>>() == size_of::<&T>()`.
- **Zero-sized enums**: A single-variant enum with zero-sized fields (or an uninhabited zero-variant enum) has size `0`.

For FFI or binary-layout stability, Rust provides explicit representation attributes:

- **`#[repr(C)]`**: Matches the platform C `enum` ABI for field-less enums, or lays out a tagged union as a C struct `{ tag, union_payload }` for enums with fields.
- **`#[repr(u8)]` / `#[repr(i32)]` / etc.**: Fixes the discriminant integer type. Combining `#[repr(C, u8)]` fixes both the tag width and the C-compatible struct-of-tag-and-union layout.

## 4. Safety and Design Guidelines for Rust Codebases

- **Never transmute unvalidated integers into enums**: Constructing an enum with a discriminant not corresponding to any declared variant is immediate Undefined Behavior, even if the value is never matched. Always use `TryFrom<u*>` or explicit `match` conversion functions.
- **Leverage uninhabited enums for type-level impossibility**: Use `core::convert::Infallible` (or custom zero-variant enums) as error types in generic traits to guarantee zero-cost infallible paths.
- **Guard `#[non_exhaustive]` across crate boundaries**: Adding `#[non_exhaustive]` to a public enum forces downstream `match` arms to include a wildcard `_`, allowing new variants to be added without breaking semver compatibility.
