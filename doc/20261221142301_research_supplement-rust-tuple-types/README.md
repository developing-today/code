# Rust Reference: Tuple Types Research Supplement

- **Batch**: `21513-b494` (`code-producer-seat`)
- **Track / Cells**: Track D (`D655-D657`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The Rust Reference -- Tuple types](https://doc.rust-lang.org/reference/types/tuple.html)

## 1. Syntax & Structural Typing

In Rust, a tuple type is a heterogeneous, fixed-arity structural product type written as a parenthesized, comma-separated list of element types:

- **Grammar**: `TupleType -> ( ) | ( ( Type , )+ Type? )`
- **Unit type (`()`)**: The zero-element tuple has a single value `()`, zero size, and alignment 1; functions without an explicit return type implicitly return `()`.
- **Single-element tuple (`(T,)`)**: Requires a trailing comma to disambiguate from parenthesized grouping `(T)`.
- **Structural identity**: Unlike `struct` types, two tuple types are identical whenever they have the same arity and identical element types in the same order.

## 2. Field Access, Destructuring & Unsized Tail

- **Positional field names**: Tuple fields are accessed by zero-based decimal integer literals (`t.0`, `t.1`, ...) or pattern destructuring (`let (a, b) = t;`).
- **Dynamically sized tail**: As a compound type, only the _last_ element of a tuple may be dynamically sized (`?Sized`), making the entire tuple `?Sized` (for example, `(u32, [u8])`).
- **Memory layout**: Tuples use the unspecified `#[repr(Rust)]` layout by default; the compiler may reorder fields and insert padding for alignment. Code must never assume C-order field offsets for Rust tuples across FFI boundaries.

## 3. Standard Library Trait Implementations & Arity Limits

Because Rust does not yet have variadic generics in stable code, standard library trait implementations on tuples (such as `Debug`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Hash`, `Default`) are macro-generated up to a fixed arity (historically 12 elements in `core`, whereas `Copy`, `Send`, `Sync`, `Unpin`, and `Sized` are compiler-derived for arbitrary arity).

## 4. Engineering Guidance

1. **Prefer named structs for domain models**: Use tuples for local multi-value returns, iterator pairs (`.enumerate()`, `.zip()`), and short-lived combinator plumbing; graduate to named structs once fields carry domain invariants or exceed 2-3 elements.
2. **Avoid FFI tuple layouts**: Never pass a Rust tuple across `extern "C"` boundaries; wrap fields in a `#[repr(C)]` struct instead.
3. **Zero-cost unit markers**: `()` occupies zero bytes and optimizes away in `Result<(), E>`, `HashMap<K, ()>`, and generic phantom slots.

## 5. References

- The Rust Reference, Tuple types (`[type.tuple]`): https://doc.rust-lang.org/reference/types/tuple.html
