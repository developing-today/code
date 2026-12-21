# Rust `std::mem::discriminant` and `Discriminant<T>` Enum Variant Tags

- **Track / Cells**: Track D (`D256`, `D257`, `D258`)
- **Batch**: `21513-b194` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Trait Surface

`pub const fn discriminant<T>(v: &T) -> Discriminant<T>` (stable since Rust 1.21.0; `const` since 1.75.0) returns an opaque `Discriminant<T>` token uniquely identifying the active variant of an enum value `v` **without inspecting or comparing its payload fields**.

- **Implemented traits**: `Discriminant<T>` implements `Copy`, `Clone`, `PartialEq`, `Eq`, `Hash`, and `Debug` regardless of whether `T` or its variant payloads implement those traits.
- **Common uses**: Testing whether two enum values share the same variant (`mem::discriminant(&a) == mem::discriminant(&b)`), or using `Discriminant<T>` as a key in a `HashMap` / `HashSet` to group or count events by enum variant without writing boilerplate match arms.

## 2. Stability, Generics, and Non-Enum Behavior

- **Non-enum types**: Calling `discriminant(&x)` on a struct, tuple, or primitive is safe (not undefined behavior), but the returned value is unspecified (typically all values of that type yield equal discriminants).
- **Stability guarantees**: Within a single compiler invocation for an unchanged enum definition, a variant's discriminant is consistent. However, discriminant values may change if the enum definition changes or across compiler versions, so they must never be serialized to disk or sent over the wire.
- **Lifetimes vs. type parameters**: `Discriminant<T>` is independent of free lifetimes in `T`, so `Discriminant<Foo<'a>>` and `Discriminant<Foo<'b>>` are compatible. By contrast, distinct type parameters (`Discriminant<Foo<A>>` vs. `Discriminant<Foo<B>>`) and higher-ranked vs. concrete trait object lifetimes (`dyn for<'a> Trait<'a>` vs. `dyn Trait<'static>`) are distinct types and may be incompatible.

## 3. Extracting Numeric Tags Safely (Avoiding Transmute UB)

- **Never transmute `Discriminant<T>`**: Transmuting `Discriminant<T>` to a primitive integer (such as `u8` or `isize`) is **undefined behavior** because its internal representation is unspecified and opaque.
- **Safe alternatives**:
  - For fieldless (unit-only) enums, cast directly with `val as isize` (or the `#[repr(u8)]` primitive type).
  - For enums with payloads that declare a primitive representation (such as `#[repr(u8)]`), read the discriminant safely via a `match` or via the documented pointer read of the leading `#[repr(u8)]` tag rather than transmuting `Discriminant<T>`.

## 4. Primary Sources

- Rust Standard Library (`std::mem::discriminant`): https://doc.rust-lang.org/std/mem/fn.discriminant.html
- Rust Standard Library (`std::mem::Discriminant`): https://doc.rust-lang.org/std/mem/struct.Discriminant.html
