# Rust `std::num::Wrapping<T>`: Intentional Modular Arithmetic

- **Track / Cells**: Track D (`D262`, `D263`, `D264`)
- **Batch**: `21513-b199` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Representation and Overflow Semantics

`std::num::Wrapping<T>` (also available in `core::num::Wrapping`) is a zero-cost newtype wrapper declared as:

```rust
#[repr(transparent)]
pub struct Wrapping<T>(pub T);
```

- **Build-mode-independent wrapping**: Standard integer operators (`+`, `-`, `*`, `<<`, `>>`, unary `-`) panic on overflow when overflow checks are enabled (the default in debug builds) and wrap in two's complement when disabled (the default in release builds). `Wrapping<T>` makes two's-complement wrapping explicit and unconditional across **both** debug and release profiles.
- **ABI transparency**: Because of `#[repr(transparent)]`, `Wrapping<T>` has the exact same memory layout and alignment as `T` (so `Wrapping<u32>` is layout-identical to `u32`).
- **Ergonomic alternative to `wrapping_*` methods**: Rather than chaining `a.wrapping_add(b).wrapping_mul(c)` in hashing, checksums, PRNGs, ring-buffer indices, or cryptographic primitives, wrapping operands once lets expressions use standard operator syntax (`Wrapping(a) + Wrapping(b)`), extracting the inner value via `.0`.

## 2. Operator Coverage and Sharp Edges

- **Arithmetic & shift traits**: Implements `Add`, `Sub`, `Mul`, `Div`, `Rem`, `Neg`, `Shl`, `Shr`, their `*Assign` variants, bitwise ops, `Sum`, and `Product` for primitive integer types.
- **Bitwise shifts**: `Wrapping<T>` shifts mask the shift count modulo the bit width of `T` (matching `wrapping_shl` / `wrapping_shr`) instead of panicking on oversized shift distances.
- **Division edge cases**: Division or remainder by zero still panics, whereas signed `MIN / -1` wraps to `MIN` (and `MIN % -1` yields `0`) rather than panicking.

## 3. Primary Sources

- Rust Standard Library -- `std::num::Wrapping`: https://doc.rust-lang.org/std/num/struct.Wrapping.html
