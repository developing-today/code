# Research Supplement: Rust `std::num::NonZero<T>` -- Niche Optimization & Overflow-Safe Arithmetic

- **Batch**: `21513-b122` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D160`-`D162`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `core::num::NonZero<T>` layout guarantees, FFI ABI compatibility, compile-time construction, and overflow-safe arithmetic methods from [`std::num::NonZeroUsize` -- Rust Standard Library](https://doc.rust-lang.org/std/num/type.NonZeroUsize.html) and [`core/num/nonzero.rs` -- Rust Standard Library Source](https://doc.rust-lang.org/src/core/num/nonzero.rs.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Guaranteed Niche Layout & FFI ABI Compatibility

- **Bit Validity & Niche Optimization**: `NonZero<T>` (generic since Rust 1.79, with type aliases `NonZeroU8`..`NonZeroUsize`, `NonZeroI8`..`NonZeroIsize`) is `#[repr(transparent)]` with the exact same layout and bit validity as `T` except that the **all-zero bit pattern is invalid**.
- **Zero-Cost `Option<NonZero<T>>`**: Thanks to the guaranteed null-pointer optimization, `Option<NonZero<T>>` has the **exact same size and alignment** as `T` (`size_of::<Option<NonZero<u32>>>() == size_of::<u32>()`) and is guaranteed **ABI-compatible with `T` across FFI** (mapping `None` to `0`).
- **Compile-Time Construction**: Because `NonZero::new(n)` and `Option::expect()` are `const fn`, non-zero constants can be validated at compile time without `unsafe` (`const TEN: NonZeroUsize = NonZeroUsize::new(10).expect("non-zero");`).

### 2.2 Non-Zero Preserving & Overflow-Safe Arithmetic

- **Overflow-Safe Methods**: Standard Rust `+`/`-`/`*` operators panic on overflow in debug builds (`overflow-checks = true`) and silently wrap in release builds (`overflow-checks = false`). On `NonZero<T>`, `checked_add`, `checked_mul`, `checked_next_power_of_two`, and `saturating_add`/`saturating_mul` preserve the non-zero invariant without wrapping to `0` (`checked_*` returns `None` on overflow).
- **Division & Power-of-Two Fast Paths**: Passing `NonZero<T>` as a divisor (`div_ceil`, `checked_div`, or `%`) statically eliminates division-by-zero branches, and `NonZero::is_power_of_two()` avoids special-casing zero on many architectures.

## 3. Architecture & Operational Guardrails

| Hazard                                                          | Root Cause                                                                                          | Guardrail                                                                                                                               |
| --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Immediate Undefined Behavior constructing `NonZero<T>` from `0` | Calling `NonZero::new_unchecked(0)` or transmuting a zeroed buffer into `NonZero<T>`                | Use `NonZero::new(v)` (including in `const` contexts) and reserve `new_unchecked` only for mathematically proven non-zero invariants    |
| Silent wraparound bugs in release builds                        | Using raw `+`/`*` on counters, buffer sizes, or timestamps instead of explicit overflow semantics   | Use `checked_*`, `saturating_*`, or `wrapping_*` explicitly to encode intended overflow behavior across both debug and release profiles |
| Wasted struct padding on optional IDs / file descriptors        | Storing `Option<u64>` (16 bytes) instead of `Option<NonZero<u64>>` (8 bytes) when `0` is a sentinel | Represent non-zero domain IDs and capacities as `NonZero<T>` to halve `Option` footprint and document the invariant in the type system  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::num::NonZeroUsize` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/num/type.NonZeroUsize.html)
- [`core/num/nonzero.rs` -- Rust Standard Library Source](https://doc.rust-lang.org/src/core/num/nonzero.rs.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Immediate Undefined Behavior constructing `NonZero<T>` from `0` | Calling `NonZero::new_unchecked(0)` or transmuting a zeroed buffer into `NonZero<T>` | Use `NonZero::new(v)` (including in `const` contexts) and reserve `new_unchecked` only for mathematically proven non-zero invariants |
  | Silent wraparound bugs in release builds | Using raw `+`/`*` on counters, buffer sizes, or timestamps instead of explicit overflow semantics | Use `checked_*`, `saturating_*`, or `wrapping_*` explicitly to encode intended overflow behavior across both debug and release profiles |
  | Wasted struct padding on optional IDs / file descriptors | Storing `Option<u64>` (16 bytes) instead of `Option<NonZero<u64>>` (8 bytes) when `0` is a sentinel | Represent non-zero domain IDs and capacities as `NonZero<T>` to halve `Option` footprint and document the invariant in the type system |
