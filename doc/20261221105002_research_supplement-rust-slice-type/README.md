# Research Supplement: Rust Slice Types (`[T]`)

- **Track / Slice**: Track D (D646-D648)
- **Batch**: `21513-b487` (`offset-producer-seat`)
- **Base Commit**: `9b5080e80b27f93a350d08a10837bb9afd6c20c5`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Slice types_ (`[type.slice]`, [doc.rust-lang.org/reference/types/slice.html](https://doc.rust-lang.org/reference/types/slice.html))

## 1. Syntax and Dynamically Sized Semantics

Written as **`[T]`** (`SliceType -> [ Type ]`), a **slice** is a **dynamically sized type (DST)** representing a contiguous view into a sequence of elements of type `T`. Because its length is known only at runtime, `[T]` does not implement `Sized` and is almost always manipulated through a pointer or smart-pointer wrapper carrying both the data pointer and the runtime element count:

| Pointer Wrapper                  | Ownership and Borrowing Semantics                                                                         |
| -------------------------------- | --------------------------------------------------------------------------------------------------------- |
| **`&[T]`** ("shared slice")      | Immutably borrows a contiguous sequence of `T` without owning the backing allocation.                     |
| **`&mut [T]`** ("mutable slice") | Exclusively, mutably borrows a contiguous sequence of `T` in place without owning the backing allocation. |
| **`Box<[T]>`** ("boxed slice")   | Owns a fixed-length heap-allocated slice (no spare capacity field, unlike `Vec<T>`).                      |

Arrays (`[T; N]`) and boxed arrays (`Box<[T; N]>`) coerce naturally to slices (`&[T]`, `&mut [T]`, `Box<[T]>`), letting APIs accept contiguous data regardless of whether it lives on the stack, in a `Vec<T>`, or in a `Box<[T]>`.

## 2. Safety Invariants (`[type.slice.safe]`)

The Rust Reference establishes two foundational invariants for every slice `[T]`:

1. **Always initialized**: All elements of a slice `[T]` are **always initialized**. Uninitialized buffers must use `&mut [MaybeUninit<T>]` rather than `&mut [T]` to avoid undefined behavior.
2. **Always bounds-checked in safe code**: Indexing (`slice[i]`) and range slicing (`slice[a..b]`) through safe methods and operators always perform runtime bounds checks, panicking (or returning `None` via `.get(...)`) rather than reading or writing out of bounds.

## 3. API Design Guidance for `developing-today/code`

- **Prefer `&[T]` / `&mut [T]` over `&Vec<T>` in function parameters**: Accepting a slice avoids unnecessary indirection and allows callers to pass arrays, sub-slices, `Vec<T>`, or `Box<[T]>` without reallocation.
- **Prefer `.get(...)` / `.split_at_checked(...)` in library code**: In workspace crates where panics are disallowed on fallible inputs, use checked slice accessors rather than `[]` indexing to propagate structured errors cleanly.
