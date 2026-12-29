# Research Supplement: Rust Reference Struct Expressions (D499-D501)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b377` / `D499-D501` (Track D)
- **Primary Sources**:
  - The Rust Reference, _Struct expressions_: https://doc.rust-lang.org/reference/expressions/struct-expr.html
  - The Rust Reference, _Type system attributes (`#[non_exhaustive]`)_: https://doc.rust-lang.org/reference/attributes/type_system.html

## 1. Syntax Forms and Supported Types

A `StructExpression` (`PathInExpression { ... }`) constructs a value of a `struct`, `enum` variant, or `union` type:

- **Field Struct Expressions**: Curly braces enclose `field: expr` initializers in any order; `Point3d { x, y: y_value, z }` uses field init shorthand whenever a local variable shares the field identifier.
- **Tuple-Struct Indexed Fields**: Decimal tuple indices may be used inside curly braces (e.g., `Color { 0: 255, 1: 127, 2: 0 }`) and combined with functional update syntax (`Color { 1: 0, ..c2 }`).
- **Unit Structs and Variants**: A unit struct or unit enum variant can be constructed either via its value-namespace path (`Gamma`, `ColorSpace::Oklch`) or via an empty struct expression referencing the type namespace (`Gamma {}`, `ColorSpace::Oklch {}`).
- **Union Constraint**: A `union` value can only be constructed with field struct expression syntax and MUST specify **exactly one** field.

## 2. Functional Update Syntax (`..base`)

A struct expression constructing a `struct` type may terminate with `..base`:

- **Type Equality**: The `base` expression MUST have the exact same struct type as the value being constructed.
- **Field Transfer**: Specified fields take their explicit values; remaining fields are moved or copied from `base` according to their types.
- **Visibility Constraint**: All fields read from `base` (as well as explicitly initialized fields) must be visible in the current module; private fields prevent external crates from using functional update syntax.

## 3. Path Resolution and `#[non_exhaustive]` Restrictions

- **Type Alias Call-Path Restriction**: For tuple-struct call expressions, the final path segment cannot refer to an associated type alias (for example, `<Unit as Tr>::T()` fails because `::T` is a type, whereas `<Enum as Tr>::T::Tuple()` succeeds).
- **`#[non_exhaustive]` Prohibition**: Outside the defining crate, structs or enum variants annotated with `#[non_exhaustive]` cannot be constructed with a `StructExpression`, including with functional update syntax (`..base`).

## 4. Architecture and Verification Notes

- Prefer `#[non_exhaustive]` on public configuration structs when future additive fields must not break downstream struct-literal call sites.
- When updating large structs with non-`Copy` fields via `..base`, audit partial moves so `base` is not reused after moved fields are consumed.
  - The Rust Reference, _Struct expressions_: https://doc.rust-lang.org/reference/expressions/struct-expr.html
  - The Rust Reference, _Type system attributes (`#[non_exhaustive]`)_: https://doc.rust-lang.org/reference/attributes/type_system.html
