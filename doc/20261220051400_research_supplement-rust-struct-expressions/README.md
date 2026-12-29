# Research Supplement: Rust Reference -- Struct Expressions (Section 8.2.8)

- **Batch**: `21513-b428` (`code-producer-seat`)
- **Track / Cells**: Track D (`D568-D570`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference, Section 8.2.8 (_Struct expressions_): https://doc.rust-lang.org/reference/expressions/struct-expr.html

## 1. Grammar and Scope (`[expr.struct.syntax]`)

A struct expression constructs a value of a `struct`, `enum` variant, or `union` type by pairing a `PathInExpression` with brace-delimited fields or a base update expression:

```text
StructExpression -> PathInExpression { ( StructExprFields | StructBase )? }
StructExprFields -> StructExprField ( , StructExprField )* ( , StructBase | ,? )
StructExprField  -> OuterAttribute* ( IDENTIFIER | ( IDENTIFIER | TUPLE_INDEX ) : Expression )
StructBase       -> .. Expression
```

Unit structs and unit enum variants (e.g., `Gamma {}`, `ColorSpace::Oklch {}`) can also be constructed using empty curly braces via the type namespace, producing the same value as their bare value-namespace path (`Gamma`, `ColorSpace::Oklch`).

## 2. Field Structs, Unions, and Tuple Struct Index Syntax

- **Field Structs (`[expr.struct.field]`)**: Named fields inside `{ ... }` may be supplied in any order using `field_name: expr`.
- **Unions (`[expr.struct.field.union-constraint]`)**: A `union` value can _only_ be created using brace struct-expression syntax and MUST specify **exactly one** field.
- **Tuple Struct Index Fields (`[expr.struct.tuple-field]`)**: Tuple structs can be constructed with brace syntax using decimal integer indices (`Color { 0: 255, 1: 127, 2: 0 }`) and combined with functional update syntax (`Color { 1: 0, ..c2 }`).
- **Field Init Shorthand (`[expr.struct.field.named]`)**: When a local binding shares a field's name, `Point3d { x, y: y_value, z }` is equivalent to `Point3d { x: x, y: y_value, z: z }`.
- **Tuple Constructor Call Path Restriction**: When invoking a tuple struct or tuple enum variant constructor as a function call, the final path segment cannot refer to a type alias (e.g., `<Unit as Tr>::T()` is an error because `::T` is a type, whereas `<Enum as Tr>::T::Tuple()` is valid).

## 3. Functional Update Syntax (`[expr.struct.update]`)

A struct expression constructing a `struct` type may end with `..base_expr`:

- **Type Equality (`[expr.struct.update.base-same-type]`)**: The base expression following `..` MUST have the exact same struct type as the value being constructed.
- **Move/Copy Semantics (`[expr.struct.update.fields]`)**: Explicitly named fields use the given expressions; all remaining fields are moved or copied out of `base_expr` according to whether their types implement `Copy`.

## 4. Verification Checklist (Integrator)

- Confirm the Rust Reference URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
