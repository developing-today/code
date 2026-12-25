# Research Supplement: Rust Reference -- Field Access Expressions (D505-D507)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b381` / `D505-D507` (Track D)
- **Primary Sources**:
  - The Rust Reference, _Field access expressions_: https://doc.rust-lang.org/reference/expressions/field-expr.html
  - The Rust Reference, _Expressions (Place and Value Contexts)_: https://doc.rust-lang.org/reference/expressions.html
  - The Rust Reference, _Call expressions_: https://doc.rust-lang.org/reference/expressions/call-expr.html

## 1. Place Expression Semantics and Mutability Propagation

A `FieldExpression` (`container.ident`) is a **place expression** evaluating to the memory location of a named field of a `struct` or `union`:

- **Place Context**: The container operand is evaluated in a place expression context. When a value expression (such as `foo().x` or `(Struct { a: 10, b: 20 }).a`) is used as the container, Rust promotes it into a temporary place before projecting the field.
- **Mutability**: When the container operand is a mutable place expression, the resulting field expression is also mutable, enabling in-place mutation and disjoint mutable borrows of distinct struct fields (`&mut s.a` and `&mut s.b`).

## 2. Automatic Dereferencing (`autoderef`) and Call Disambiguation

- **Autoderef (`expr.field.autoref-deref`)**: If the container operand's type implements `Deref` (or `DerefMut` when evaluated in a mutable place context), the compiler automatically dereferences it as many times as needed to locate the named field (for example, accessing a field through `&T`, `&mut T`, `Box<T>`, or `Arc<T>`).
- **Method-Call Precedence (`expr.field.not-method-call`)**: A field expression cannot be followed directly by a parenthesized argument list (`mystruct.function_field()`), because the parser unconditionally parses `expr.ident(...)` as a `MethodCallExpression`. To invoke a callable stored in a struct field, wrap the field expression in parentheses: `(mystruct.function_field)()`. By contrast, `TupleIndexingExpression` (`tuple.0()`) can serve directly as a call operand because method names cannot be numeric.

## 3. Architecture and Verification Notes

- When wrapping a struct in a smart pointer that implements `Deref`, remember that inherent methods on the smart pointer take precedence over methods on the target, whereas field access autoderefs transparently into the referent.
- Avoid field names that collide with common trait/inherent method names on callable fields so callers do not confuse `s.cb()` (method lookup) with `(s.cb)()` (field invocation).
  - The Rust Reference, *Field access expressions*: https://doc.rust-lang.org/reference/expressions/field-expr.html
  - The Rust Reference, *Expressions (Place and Value Contexts)*: https://doc.rust-lang.org/reference/expressions.html
  - The Rust Reference, *Call expressions*: https://doc.rust-lang.org/reference/expressions/call-expr.html
