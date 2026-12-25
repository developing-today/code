# Rust Reference: Type Coercions

- **Track**: Track D (`D769-D771`)
- **Batch**: `21513-b580` (`offset-producer-seat`)
- **Primary Source**: The Rust Reference, _Type coercions_ (`https://doc.rust-lang.org/reference/type-coercions.html`). Originally defined in RFC 401 and expanded in RFC 1558.

## 1. Definition and Relationship to Explicit Casts

Type coercions in Rust are implicit, compiler-inserted operations that convert a value from one type to another at well-defined **coercion sites**. Unlike C/C++ implicit numeric conversions, Rust coercions are tightly constrained (for example, integer width conversions are never implicit). Every conversion permitted as an implicit coercion can also be requested explicitly with the `as` cast operator (`[coerce.as]`).

## 2. Coercion Sites and Propagation

A coercion only occurs where the expected target type is explicit or determined by propagation without relying on unconstrained type inference (`[coerce.site.intro]`):

- **Direct Coercion Sites**:
  - `let`, `const`, and `static` bindings with explicit type annotations.
  - Function and method call arguments (actual parameter coerced to formal parameter type, e.g., `&mut 42` to `&i8`).
  - Function return results (tail expressions of blocks without a trailing semicolon, and `return` expressions, e.g., `&u32` coerced to `&dyn Display`).
  - Struct, enum variant, and union field initializers.
- **Coercion-Propagating Sub-Expressions (`[coerce.site.subexpr]`)**:
  - Array literals and repeat expressions (`[expr; N]` propagates coercion to target element type `U`).
  - Tuple expressions `(e_0, ..., e_n)` coerced to `(U_0, ..., U_n)` propagate component-wise to each `e_i` for `U_i`.
  - Parenthesized expressions and block tail expressions propagate recursively.

## 3. Permitted Coercion Kinds and Unsized Coercions

Core coercions include reflexive subtyping (`T` to `U` when `T` is a subtype of `U`), reference/pointer weakening (`&mut T` to `&T`, `*mut T` to `*const T`, `&T` to `*const T`), `Deref` / `DerefMut` coercions (`&T` to `&U` when `T: Deref<Target = U>`), function item and non-capturing closure coercions to `fn` pointers, never-type (`!`) coercion to any type, and **unsized coercions** (`[coerce.unsize.intro]`):

- **Built-in `Unsize<U>` Coercions**:
  - Fixed-size array `[T; n]` to dynamically sized slice `[T]`.
  - Concrete type `T` implementing trait `U` to trait object `dyn U`.
  - Trait upcasting / auto-trait adjustment: `dyn T` to `dyn U` when `U` is a supertrait of `T`; dropping auto traits (`dyn T + Auto` to `dyn U`); adding auto traits when the principal trait already has that auto trait as a supertrait (e.g., `trait T: U + Send {}` permits `dyn T` to `dyn T + Send` or `dyn U + Send`).
  - Struct tail unsizing: `Foo<..., T, ...>` to `Foo<..., U, ...>` when `Foo` is a struct, `T: Unsize<U>`, only the last field involves `T`, and if that field has type `Bar<T>`, then `Bar<T>: Unsize<Bar<U>>`.
- **Smart Pointer Coercion (`CoerceUnsized`)**: A pointer-like wrapper `Foo<T>` can implement `CoerceUnsized<Foo<U>>` when `T: Unsize<U>` or `T: CoerceUnsized<U>`. While unsized coercion behavior is stable, the `Unsize` and `CoerceUnsized` traits themselves remain unstable for direct user implementation.

## 4. Least Upper Bound (LUB) Coercions

When multiple expressions must unify to a single common type without an outer explicit target, the compiler performs a **Least Upper Bound (LUB) coercion** (`[coerce.least-upper-bound.intro]`). LUB coercion is used **exclusively** in three contexts:

1. Finding the common type across branches of an `if` / `else` chain.
2. Finding the common type across arms of a `match` expression.
3. Finding the common element type across elements of an array literal.

## 5. Spec-Gen Invariants

- Never assume coercion occurs across generic type parameters outside explicit coercion sites (e.g., passing `Vec<&mut T>` where `Vec<&T>` is expected is governed by variance, not coercion).
- Treat LUB coercion strictly as a three-site rule (`if`, `match`, array elements) when diagnosing type-mismatch errors or designing trait-object APIs.
