# Track D Supplement (D106-D108): Rust std::mem::transmute Semantics, UB Traps & Safe Alternatives

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language, Memory Safety & Concurrency) -- `D106`, `D107`, `D108`
- **Created**: 2026-12-12T22:45:00Z

## 1. Scope & Motivation

`std::mem::transmute::<Src, Dst>` reinterprets the raw bits of a value of type
`Src` as a value of type `Dst` via a bitwise move followed by forgetting the
original. Because the compiler checks only that `Src` and `Dst` have equal size
at compile time, every other safety invariant (validity, padding, pointed-to
alignment, lifetime soundness, and pointer provenance) falls entirely on the
programmer, making `transmute` an absolute last resort.

## 2. Core Undefined Behavior Traps (`D106`)

| Trap Category                     | What Goes Wrong                                                                                                                                                                                        |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Bit-Pattern Validity**          | Both input and output MUST be valid values of their respective types (e.g., transmuting `u8` value `2` into `bool`, `0` into `NonZeroU32`, or invalid discriminant into an `enum` is immediate UB)     |
| **Padding Bytes**                 | Because `transmute` passes values by value, any padding bytes in `Src` or `Dst` are **not guaranteed to be preserved** -- transmuting a padded struct to `[u8; N]` can read uninitialized padding (UB) |
| **Pointed-To Alignment**          | While `Src` and `Dst` themselves are aligned by value, transmuting pointers/references (`&u8` -> `&u32`, `*const u8` -> `*const u64`) without verifying target alignment causes UB                     |
| **Pointer-to-Integer in `const`** | Transmuting pointers to integers (`*const ()` -> `usize`) in a `const` context is UB unless the pointer originated from an integer; integer operations on the result abort const evaluation            |

## 3. Preferred Safe & Narrow Alternatives (`D107`)

Replace `std::mem::transmute` with narrower, intent-revealing operations
whenever possible:

- **Primitive Byte/Float Conversions**: Use `u32::from_ne_bytes`,
  `f32::to_bits`, `f32::from_bits`, and `char::from_u32` instead of
  transmuting integers, byte arrays, or floats.
- **Pointer Casting & Provenance**: Use `pointer::cast::<T>()` for raw pointer
  type changes and strict-provenance methods (`addr()`, `with_addr()`) instead
  of transmuting between pointers and `usize`.
- **Zero-Copy Struct Casting**: For wire-format structs (`#[repr(C)]`), prefer
  audited derive-checked crates (`bytemuck::Pod`/`Zeroable` or `zerocopy`) that
  statically reject padding and invalid bit patterns.

## 4. Audit Checklist (`D108`)

- Every remaining `transmute` call in a codebase should carry a `// SAFETY:`
  comment proving: (1) explicit representation (`#[repr(C)]` or
  `#[repr(transparent)]`, never default `#[repr(Rust)]` layout assumptions),
  (2) total bit-pattern validity of `Dst`, (3) absence of uninitialized padding
  reads, and (4) lifetime and variance soundness.

## 5. Primary References

- Rust Standard Library Documentation -- `std::mem::transmute`:
  https://doc.rust-lang.org/std/mem/fn.transmute.html
  | Trap Category | What Goes Wrong |
  | --- | --- |
  | **Bit-Pattern Validity** | Both input and output MUST be valid values of their respective types (e.g., transmuting `u8` value `2` into `bool`, `0` into `NonZeroU32`, or invalid discriminant into an `enum` is immediate UB) |
  | **Padding Bytes** | Because `transmute` passes values by value, any padding bytes in `Src` or `Dst` are **not guaranteed to be preserved** -- transmuting a padded struct to `[u8; N]` can read uninitialized padding (UB) |
  | **Pointed-To Alignment** | While `Src` and `Dst` themselves are aligned by value, transmuting pointers/references (`&u8` -> `&u32`, `*const u8` -> `*const u64`) without verifying target alignment causes UB |
  | **Pointer-to-Integer in `const`** | Transmuting pointers to integers (`*const ()` -> `usize`) in a `const` context is UB unless the pointer originated from an integer; integer operations on the result abort const evaluation |
