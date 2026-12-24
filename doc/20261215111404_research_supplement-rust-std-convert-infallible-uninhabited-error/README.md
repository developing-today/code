# Rust `std::convert::Infallible`: Uninhabited Error Type for Infallible Conversions

- **Track / Cells**: Track D (`D268`, `D269`, `D270`)
- **Batch**: `21513-b203` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Uninhabited Type Semantics and Trait Integration

`std::convert::Infallible` (re-exported from `core::convert::Infallible`) is an empty, uninhabited enum:

```rust
pub enum Infallible {}
```

Because `Infallible` has **zero variants**, no value of type `Infallible` can ever be constructed in safe Rust. It acts as the standard library's stable placeholder for the `!` (never) type in fallible APIs whose concrete implementation cannot fail:

- **Blanket `TryFrom` / `TryInto` bridge**: The standard library implements `impl<T, U> TryFrom<U> for T where U: Into<T>` with `type Error = Infallible`, allowing any infallible `From`/`Into` conversion to satisfy generic bounds expecting `TryFrom` or `TryInto`.
- **Infallible `FromStr` & generic traits**: Types whose `FromStr` parsing cannot fail (such as `String`) set `type Err = Infallible`, letting callers unwrap statically via `match res { Ok(v) => v, Err(never) => match never {} }` without a runtime panic branch.

## 2. Layout Optimization and Future Compatibility

- **Zero-cost `Result<T, Infallible>` niche**: Because `Infallible` is uninhabited, the Rust compiler knows the `Err` discriminant is unreachable and optimizes `size_of::<Result<T, Infallible>>() == size_of::<T>()` with no runtime tag overhead.
- **Exhaustive error handling**: Matching an `Infallible` value with an empty `match e {}` proves unreachability at compile time (unlike `.unwrap()`, which remains syntactically valid even if a trait's error type later changes to a fallible error).
- **Future `!` alias**: The standard library documents that `Infallible` is intended to become a type alias for the `!` never type once `!` stabilizes across all type positions.

## 3. Primary Sources

- Rust Standard Library -- `std::convert::Infallible`: https://doc.rust-lang.org/std/convert/enum.Infallible.html
