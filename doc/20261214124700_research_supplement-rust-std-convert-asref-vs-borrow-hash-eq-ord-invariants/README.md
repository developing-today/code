# Research Supplement: Rust `std::convert::AsRef` vs `std::borrow::Borrow` -- Invariants & Reflexivity

- **Batch**: `21513-b158` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D208`-`D210`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Rust's standard library documentation for [`std::convert::AsRef`](https://doc.rust-lang.org/std/convert/trait.AsRef.html), [`std::convert`](https://doc.rust-lang.org/std/convert/index.html), and [`std::borrow::Borrow`](https://doc.rust-lang.org/std/borrow/trait.Borrow.html), clarifying the semantic and coherence differences between `AsRef<T>` and `Borrow<T>` despite their identical `&self -> &T` method signatures.

## 2. Identical Signatures, Distinct Semantic Contracts (`D208`)

Both traits expose a single infallible method (`fn as_ref(&self) -> &T` vs `fn borrow(&self) -> &T` where `T: ?Sized`), but their contracts differ fundamentally:

- **`Borrow<T>` equivalence invariant**: `Borrow` requires that `Eq`, `Ord`, and `Hash` behave identically for the borrowed `&T` and the owned value (`x.borrow() == y.borrow()` matches `x == y`, with matching ordering and hashing). Collections like `HashMap::get` and `BTreeMap::get` rely on this invariant so a `&str` lookup finds a `String` key reliably.
- **`AsRef<T>` cheap projection without equivalence**: `AsRef` performs any cheap, infallible reference-to-reference conversion without requiring `Eq`/`Ord`/`Hash` equivalence. Consequently, exposing a single field of a multi-field struct is valid for `AsRef`, whereas implementing `Borrow` for a single field violates `Borrow`'s contract if other fields participate in `Eq`/`Hash`/`Ord`.

## 3. Reflexivity and Generic Blanket Implementations (`D209`)

- **`Borrow<T>` is universally reflexive**: `std` provides a blanket `impl<T: ?Sized> Borrow<T> for T`, allowing a generic function taking `B: Borrow<T>` to accept either an owned `T` or a reference `&T` seamlessly.
- **`AsRef<T>` is NOT universally reflexive**: `AsRef<T>` has blanket forwarding impls for `&T` and `&mut T` (`impl<T: AsRef<U> + ?Sized, U: ?Sized> AsRef<U> for &T`), **not** a blanket `impl<T> AsRef<T> for T`. Individual types (such as `Vec<T>`, `[T]`, `str`) must add reflexive `AsRef` impls explicitly, and downstream crates cannot add missing `AsRef<T> for T` impls on `std` types due to Rust's orphan rules.

## 4. `Deref` Coercion and Fallible/Costly Conversion Guidance (`D210`)

- **Prefer `Deref` coercion over `.as_ref()` for smart pointers**: Calling `x.as_ref()` solely to dereference a `Box<T>` or `Arc<T>` is discouraged; write `&x` instead. Smart-pointer types implementing `Deref` that also want generic `AsRef` forwarding should forward through `self.deref().as_ref()`.
- **Infallible & cheap only**: Neither `AsRef` nor `Borrow` should perform costly work or fail; use `From` / `TryFrom` (consuming) or a dedicated method returning `Option` / `Result` when conversions allocate or can fail.

## 5. Actionable Engineering & Lint Takeaways

1. **Use `Borrow<T>` for collection/key lookups and APIs requiring `Eq`/`Ord`/`Hash` equivalence; use `AsRef<T>` for flexible input parameters (`AsRef<Path>`, `AsRef<str>`, `AsRef<[u8]>`)**: Pick the trait whose semantic contract matches the caller's needs.
2. **Never implement `Borrow<Field>` on a struct whose `Eq`/`Hash`/`Ord` depends on additional fields**: Doing so silently corrupts `HashMap`/`BTreeMap` lookups; implement `AsRef<Field>` instead.
3. **Remember `AsRef` is not automatically reflexive for arbitrary `T`**: Test generic `T: AsRef<U>` bounds with both owned and borrowed concrete types.

## 6. References

- [Rust Standard Library: `std::convert::AsRef`](https://doc.rust-lang.org/std/convert/trait.AsRef.html)
- [Rust Standard Library: `std::convert` Module Overview](https://doc.rust-lang.org/std/convert/index.html)
- [Rust Standard Library: `std::borrow::Borrow`](https://doc.rust-lang.org/std/borrow/trait.Borrow.html)
