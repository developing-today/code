# Research Supplement: Rust Reference -- Numeric Types

- **Batch**: `21513-b498` (`code-producer-seat`, Track D `D661-D663`)
- **Primary Source**: _The Rust Reference -- Numeric types_ (`[type.numeric]`, [doc.rust-lang.org/reference/types/numeric.html](https://doc.rust-lang.org/reference/types/numeric.html)).
- **Related References**: _The Rust Reference -- Type Cast Expressions (`as`)_ ([operator-expr.html](https://doc.rust-lang.org/reference/expressions/operator-expr.html#type-cast-expressions)), IEEE 754-2008 Floating-Point Arithmetic.

## 1. Taxonomy of Rust Numeric Types

Rust defines three families of primitive numeric types with explicit bit widths and representation guarantees rather than C's platform-dependent `int`/`long` hierarchy:

### 1.1 Fixed-Width Integer Types (`[type.numeric.int]`)

- **Unsigned integers** (`[type.numeric.int.unsigned]`): `u8`, `u16`, `u32`, `u64`, `u128`. Represent non-negative integers in `[0, 2^N - 1]` using standard binary representation.
- **Signed integers** (`[type.numeric.int.signed]`): `i8`, `i16`, `i32`, `i64`, `i128`. Represent integers in `[-2^(N-1), 2^(N-1) - 1]` using **two's complement** representation across all targets.

### 1.2 Pointer-Sized Integer Types (`[type.numeric.int.size]`)

- `usize` (unsigned) and `isize` (signed): Bit width equals the number of bits required to reference any location in memory on the target platform (e.g., 32 bits on 32-bit targets, 64 bits on 64-bit targets).
- Guaranteed to be at least 16 bits wide in Rust, and used canonically for slice/array indexing, memory offsets, and allocation sizes.
- Unlike C's `size_t`, Rust never implicitly widens or narrows between `usize` and `u64`/`u32`; conversions must be explicit (`try_from`, `as`, or `from` where lossless).

### 1.3 Floating-Point Types (`[type.numeric.float]`)

- `f32`: IEEE 754-2008 `binary32` single-precision floating-point number (1 sign bit, 8 exponent bits, 23 significand bits).
- `f64`: IEEE 754-2008 `binary64` double-precision floating-point number (1 sign bit, 11 exponent bits, 52 significand bits).
- Both support `-0.0`, `+0.0`, `-inf`, `+inf`, and `NaN` values. Because `NaN != NaN`, `f32` and `f64` implement `PartialEq` and `PartialOrd`, not `Eq` or `Ord` (though `f32::total_cmp` and `f64::total_cmp` provide IEEE 754 `totalOrder` ordering).

## 2. Literal Type Inference and Defaults

- Unsuffixed integer literals (e.g., `42`) default to `i32` if type inference does not constrain them to another integer type.
- Unsuffixed floating-point literals (e.g., `3.14`) default to `f64` if unconstrained.
- Explicit type suffixes (`42u64`, `0xff_u8`, `1.0f32`) pin the exact type without relying on surrounding context.

## 3. Arithmetic, Overflow, and Cast Semantics

- **Integer overflow**: In debug builds (`overflow-checks = true`), standard arithmetic operators (`+`, `-`, `*`, `/`, `%`, unary `-`) panic on overflow. In release builds (`overflow-checks = false`), they wrap in two's complement (never Undefined Behavior). Code requiring deterministic semantics across profiles should use explicit methods: `checked_*`, `wrapping_*`, `saturating_*`, or `overflowing_*`.
- **Division and remainder**: Division by zero and `MIN / -1` (or `MIN % -1`) for signed integers always panic in both debug and release builds.
- **Numeric `as` casts**:
  - Integer-to-integer casts truncate when narrowing and sign-extend (signed source) or zero-extend (unsigned source) when widening.
  - Float-to-integer `as` casts saturate to `MIN`/`MAX` on out-of-range values and yield `0` for `NaN` (stabilized in Rust 1.45, eliminating earlier UB).
  - Integer-to-float casts round to nearest, ties to even (IEEE 754 `roundTiesToEven`).

## 4. Layout, Alignment, and FFI Considerations

- Fixed-width integer and float sizes are exact (`size_of::<u32>() == 4`, `size_of::<f64>() == 8`), while alignment is target-dependent (for example, `i64`/`u64`/`f64` may have 4-byte alignment on 32-bit x86 and 8-byte alignment on x86_64/aarch64; `i128`/`u128` alignment follows target C ABI updates in recent Rust/LLVM).
- For FFI with C, prefer `core::ffi::c_int`, `c_long`, `c_size_t`, etc., rather than assuming `i32` or `usize` matches a C type on every ABI.

## 5. References

1. _The Rust Reference -- Numeric types_: https://doc.rust-lang.org/reference/types/numeric.html
2. _The Rust Reference -- Type Cast Expressions_: https://doc.rust-lang.org/reference/expressions/operator-expr.html#type-cast-expressions
