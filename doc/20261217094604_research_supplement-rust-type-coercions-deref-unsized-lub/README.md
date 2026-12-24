# Rust Reference: Implicit Type Coercions, Unsized Coercions, and LUB Resolution

- **Batch**: `21513-b293` (`Track D`, cells `D388`-`D390`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**:
  - https://doc.rust-lang.org/reference/type-coercions.html (The Rust Reference -- Type Coercions)

## 1. Coercion Sites and Propagation

Type coercions in Rust are tightly restricted implicit conversions performed automatically by the compiler only at explicit **coercion sites** (where the target type is known or propagated without unconstrained type inference). Every implicit coercion can also be triggered explicitly via the `as` cast operator.

Common coercion sites include `let` bindings with explicit type annotations, function/method arguments, function `return` expressions, struct/tuple field initializers, and `static`/`const` items. When a coercion-propagating expression (such as an array literal, block tail, `if`, or `match`) occupies a coercion site, coercion propagates recursively into its relevant sub-expressions.

## 2. Allowed Coercion Forms

Rust permits coercions along a fixed set of rules (composed transitively where allowed):

- **Subtyping (Reflexive / Variance)**: `T` to `U` when `T` is a subtype of `U` (e.g., lifetime variance).
- **Reference and Pointer Weakening**: `&mut T` -> `&T`, `&mut T` -> `*mut T`, `&T` -> `*const T`, `*mut T` -> `*const T`.
- **`Deref` Coercion**: `&T` -> `&U` (and `&mut T` -> `&mut U` via `DerefMut`) when `T: Deref<Target = U>`, enabling `&String` -> `&str` and `&Vec<T>` -> `&[T]`.
- **Function / Closure Coercions**: Non-capturing closures and zero-sized function item types coerce to function pointers (`fn(...) -> ...`).
- **Never Type (`!`)**: Coerces to any type `T`.
- **Unsized Coercions**: Pointer constructors `TyCtor(T)` (`&T`, `&mut T`, `*const T`, `*mut T`, `Box<T>`, or smart pointers implementing `CoerceUnsized`) coerce to `TyCtor(U)` when `T: Unsize<U>`.

## 3. Unsized Coercions and Trait Upcasting

Built-in `Unsize<U>` implementations cover:

1. **Array to Slice**: `[T; N]` -> `[T]`.
2. **Concrete Type to Trait Object**: `T` -> `dyn Trait` when `T: Trait`.
3. **Trait Object Upcasting and Auto-Trait Adjustments**: `dyn T` -> `dyn U` when `U` is a supertrait of `T`. This also permits dropping auto traits (`dyn T + Auto` -> `dyn U`) and adding an auto trait when the principal trait already has that auto trait as a supertrait (e.g., given `trait T: U + Send {}`, `dyn T` coerces to `dyn T + Send` or `dyn U + Send`).
4. **Struct Tail Unsizing**: `Foo<..., T, ...>` -> `Foo<..., U, ...>` when `Foo` is a struct, `T: Unsize<U>`, only the **last** field involves `T`, and if that field has type `Bar<T>`, `Bar<T>: Unsize<Bar<U>>`. (The `Unsize` and `CoerceUnsized` traits themselves remain unstable for direct user implementation, even though the built-in coercions are stable.)

## 4. Least Upper Bound (LUB) Coercions

When multiple expressions must agree on a single inferred result type -- strictly in `if`/`else` branches, `match` arms, array element literals, and closure/function return expressions -- `rustc` computes a **Least Upper Bound (LUB)** coercion iteratively:

1. Initialize target type `T_t = T_0` from the first branch/element.
2. For each subsequent type `T_i`:
   - If `T_i` coerces to `T_t`, keep `T_t`.
   - Else if `T_t` coerces to `T_i`, replace `T_t = T_i`.
   - Otherwise, compute a mutual supertype of `T_t` and `T_i` as the new `T_t` (or fail type checking if none exists).
