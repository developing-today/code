# Research Supplement: The Rust Reference -- Generics

- **Batch**: `21513-b356` (`code-producer-seat`)
- **Track / Cells**: Track D (`D472`-`D474`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Generics_ -- https://doc.rust-lang.org/reference/items/generics.html

## 1. Generic Parameter Kinds and Ordering Rules (D472)

Functions, type aliases, structs, enumerations, unions, traits, and implementations may be parameterized over three kinds of generic parameters:

1. **Lifetime Parameters** (`'a`, `'b`): Parameterize borrow lifetimes; may carry outlives bounds (`'a: 'b`).
2. **Type Parameters** (`T`, `U = i32`): Parameterize types; may carry trait/lifetime bounds (`T: Clone + 'static`) and default types (defaults allowed on structs, enums, unions, traits, and type aliases -- NOT on functions or `impl` blocks).
3. **Const Parameters** (`const N: usize = 4`): Parameterize compile-time constant values of permitted structural-equality types (primitive integers, `char`, `bool`; defaults permitted on type/trait definitions).

- **Strict Ordering Constraint**: In any `GenericParams` list (`<...>`), **all lifetime parameters MUST precede all type and const parameters**. Type and const parameters may be interleaved, and any parameter with a default value MUST NOT be followed by a type or const parameter without a default (unless an outer rule permits trailing defaults).

## 2. `where` Clauses, Higher-Ranked Bounds, and Monomorphization (D473)

- **`where` Clauses**: Provide an expressive alternative to inline bounds, supporting bounds on arbitrary types (not just bare type parameters), such as associated types (`T::Item: Display`), concrete/compound types (`Option<T>: Debug`), lifetime outlives (`'a: 'b`), and Higher-Ranked Trait Bounds (`for<'a> F: Fn(&'a str) -> &'a str`).
- **Implicit `Sized` Bound**: Every type parameter `T` has an implicit `T: Sized` bound unless explicitly relaxed with `T: ?Sized` (relaxation `?Trait` is valid only for `Sized` in stable Rust and cannot be negated on arbitrary traits).
- **Monomorphization**: Generic items are statically specialized (monomorphized) at compile time for each distinct concrete set of type and const arguments used, yielding zero-cost static dispatch (at the trade-off of larger compiled binary code size compared to `dyn Trait` dynamic dispatch).
- **Attributes on Generic Parameters**: Only outer attributes (such as `#[cfg(...)]` or `#[allow(...)]`) are permitted on individual generic parameters; inner attributes are rejected.

## 3. Spec-Gen Invariants and Test Targets (D474)

- **Parameter Scope & Shadowing**: Generic parameters are in scope throughout the item's signature, `where` clause, and body, EXCEPT that inner items (such as a `fn` or `struct` declared inside a generic `fn`) CANNOT capture outer function type/const generic parameters (`E0401`).
- **Rust Compiler & Type-System Test Targets**:
  1. Verify declaring a type parameter before a lifetime parameter (`struct S<T, 'a>(&'a T);`) fails compilation with a generic parameter ordering error.
  2. Verify `T: ?Sized` allows `struct Wrapper<T: ?Sized>(T);` to instantiate with `[u8]` or `str`, whereas omitting `?Sized` rejects unsized type arguments.
  3. Verify a nested `fn inner()` inside `fn outer<T>()` referencing `T` fails with `E0401` (can't use generic parameters from outer item).
  4. Verify const generic parameters (`struct Matrix<const R: usize, const C: usize>`) distinguish `Matrix<2, 3>` from `Matrix<3, 2>` as distinct nominal types.
- **Primary Source**: The Rust Reference, *Generics* -- https://doc.rust-lang.org/reference/items/generics.html
