# Research Supplement: Rust `std::str::FromStr` vs `std::convert::TryFrom<&str>`

- **Batch**: `21513-b161` (`code-producer-seat`)
- **Track / Cells**: Track D (`D211`-`D213`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [FromStr in `std::str` - Rust Documentation](https://doc.rust-lang.org/std/str/trait.FromStr.html) and [TryFrom in `std::convert` - Rust Documentation](https://doc.rust-lang.org/std/convert/trait.TryFrom.html), clarifying when a Rust type should implement `FromStr`, when it needs `TryFrom<&'a str>`, and the trait design invariants that govern parsing and fallible conversion.

## 2. `FromStr` Semantics, `str::parse`, and `Display` Round-Tripping (`D211`)

- **Core signature**:
  `pub trait FromStr: Sized { type Err; fn from_str(s: &str) -> Result<Self, Self::Err>; }`
- **Implicit ergonomics via `str::parse`**: `FromStr::from_str` is most commonly invoked implicitly through `str::parse` (for example, `"(1,2)".parse::<Point>()` or type-inferred `"(1,2)".parse()`).
- **`Display` round-trip expectation**: The standard library documentation warns that implementing both `Display` and `FromStr` where the formatted `Display` output cannot be parsed back with `FromStr` can surprise callers.
- **Not dyn-compatible**: Because `FromStr` requires `Self: Sized` and returns `Self`, the trait is not dyn-compatible (formerly "object safe").

## 3. Lifetime Constraints: Where `TryFrom<&'a str>` Takes Over (`D212`)

- **No lifetime parameter on `FromStr`**: `FromStr` has no lifetime parameter linking the input `&str` to `Self`. As a result, `FromStr` can only parse owned types that do not borrow from the input string (for example, an `i32` or a struct containing `i32`, never a `&i32` or a struct holding `&'a str`).
- **Borrowing parsers via `TryFrom<&'a str>`**: `std::convert::TryFrom<T>` handles simple, safe, fallible conversions in a controlled way and is the reciprocal of `TryInto`. Because `TryFrom` is generic over the input type, implementing `TryFrom<&'a str> for BorrowedView<'a>` enables zero-copy validated views that borrow directly from the input slice.

## 4. Interplay Between `FromStr` and `TryFrom<&str>` (`D213`)

- **No blanket bridge in `std`**: Because of coherence rules and overlapping trait impls, `std` does not provide a blanket `impl<T: FromStr> TryFrom<&str> for T`. Implementing `FromStr` gives `str::parse()` (and CLI/config ecosystem compatibility), while implementing `TryFrom<&str>` additionally provides `TryInto` for generic fallible conversion bounds.
- **Error-type precision**: Each `FromStr` implementation defines an implementation-specific `type Err` (such as `ParseIntError`, `AddrParseError`, or infallible `!` for `String`), making parse failures strongly typed for callers.

## 5. Actionable Engineering Takeaways

1. **Implement `FromStr` for owned, parseable domain types**: Keep `Display` output round-trippable through `FromStr` wherever both traits are implemented.
2. **Use `TryFrom<&'a str>` for zero-copy borrowed wrappers**: Reach for `TryFrom<&'a str>` whenever the parsed struct needs to retain slices referencing the input buffer.
3. **Avoid duplicate parsing logic when providing both traits**: Delegate `TryFrom<&str>` directly to `FromStr::from_str` (sharing the same `Error` type) so validation rules never drift.

## 6. References

- [FromStr in `std::str` - Rust Documentation](https://doc.rust-lang.org/std/str/trait.FromStr.html)
- [TryFrom in `std::convert` - Rust Documentation](https://doc.rust-lang.org/std/convert/trait.TryFrom.html)
