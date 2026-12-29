# Rust Raw Borrow Operators (`&raw const` and `&raw mut`, RFC 2582 / Rust 1.82.0)

- **Track / Cells**: Track D (`D355`-`D357`)
- **Batch**: `21513-b269`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

Stabilized in **Rust 1.82.0** (October 17, 2024; specified in **RFC 2582**), the native raw borrow operators **`&raw const expr`** and **`&raw mut expr`** construct `*const T` and `*mut T` raw pointers directly from a place expression without ever creating an intermediate Rust reference (`&T` or `&mut T`).

These operators supersede the `core::ptr::addr_of!` and `core::ptr::addr_of_mut!` macros (introduced in Rust 1.51 and now soft-deprecated in favor of native syntax).

## Why Intermediate References Cause Undefined Behavior

In Rust, creating a reference `&T` or `&mut T` immediately asserts strict validity invariants -- the pointed-to memory must be non-null, properly aligned for `T`, dereferenceable, and initialized (for types with validity requirements), and `&mut T` additionally asserts uniqueness. Even if a reference is cast immediately via `&p.field as *const T`, the intermediate reference already triggers Undefined Behavior (UB) when `p.field` is:

- An unaligned field inside a `#[repr(packed)]` struct (rejected by compiler error `E0793`).
- Uninitialized memory (such as fields inside `MaybeUninit<T>`).
- Memory behind a raw pointer where reference aliasing rules would otherwise be violated.

## Native Syntax and Place-Expression Semantics

```rust
#[repr(packed)]
struct Packed {
    not_aligned_field: i32,
}

fn read_packed(p: &Packed) -> i32 {
    let ptr: *const i32 = &raw const p.not_aligned_field;
    // Direct `*ptr` dereference would still be UB because `ptr` is unaligned.
    unsafe { ptr.read_unaligned() }
}
```

Key design benefits highlighted in the Rust 1.82.0 release notes:

1. **Explicit Place Expressions**: Native `&raw const` / `&raw mut` syntax makes it syntactically clear that the operand is evaluated as a **place expression** rather than a value expression.
2. **Pointer Provenance Alignment**: Moving away from the term "address-of" (`addr_of!`) avoids reinforcing the misconception that a Rust pointer is merely a numeric memory address; raw borrows preserve pointer provenance cleanly.
3. **Zero Macro Boilerplate**: No `core::ptr::addr_of!` import is required, and creating a raw pointer to a valid place is safe (dereferencing or reading through the resulting raw pointer still requires `unsafe`, and unaligned pointers must be accessed via `read_unaligned` / `write_unaligned`).

## Primary Sources

- [Announcing Rust 1.82.0 (Official Rust Blog)](https://blog.rust-lang.org/2024/10/17/Rust-1.82.0/)
