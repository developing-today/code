# Track D Supplement (D109-D111): Rust std::alloc::GlobalAlloc, Layout Invariants & ZST Safety Rules

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language, Memory Safety & Concurrency) -- `D109`, `D110`, `D111`
- **Created**: 2026-12-12T23:56:00Z

## 1. Scope & Motivation

Custom arenas, slab allocators, FFI buffers, and low-level collections in Rust
interact directly with `std::alloc::GlobalAlloc` and `std::alloc::Layout`.
Several subtle preconditions -- most notably the **zero-sized allocation UB
rule** and the `isize::MAX` rounded-size bound -- frequently trigger undefined
behavior under Miri or allocator hardening if treated like C's `malloc(0)`.

## 2. `Layout` Invariants (`D109`)

Every valid `std::alloc::Layout` upholds two non-negotiable invariants:

| Invariant              | Requirement                                                                                                           | Failure Mode if Violated (`from_size_align_unchecked`)                                   |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| **Alignment**          | Non-zero power of two (`align.is_power_of_two()`)                                                                     | Immediate UB in `Layout::from_size_align_unchecked` and allocator dispatch               |
| **Rounded Size Bound** | `size`, when rounded up to the nearest multiple of `align`, MUST NOT overflow `isize::MAX` (`<= isize::MAX as usize`) | Immediate UB; violates LLVM/Rust pointer-offset (`GEP inbounds`) signed-difference rules |

- Always construct layouts with checked `Layout::from_size_align`,
  `Layout::new::<T>()`, or `Layout::array::<T>(n)` unless invariants are
  statically proven.

## 3. Zero-Sized Allocation UB & ZST Conventions (`D110`)

- **Zero-Sized Calls Are UB**: Calling `GlobalAlloc::alloc`,
  `GlobalAlloc::alloc_zeroed`, `GlobalAlloc::dealloc`, or `GlobalAlloc::realloc`
  with a zero-sized `Layout` (or `new_size == 0` in `realloc`) results in
  **undefined behavior** -- unlike POSIX `malloc(0)`.
- **Standard Library Pattern**: Collections such as `Vec<T>` and `Box<T>` NEVER
  invoke the global allocator when `size_of::<T>() == 0` or capacity is `0`;
  instead, they store a well-aligned, non-null dangling pointer
  (`NonNull::dangling()`) and skip `dealloc` on drop.
- **Exact Layout Match on `dealloc`**: The `layout` passed to `dealloc` MUST
  match the exact `layout` used to allocate (or the updated `(new_size, align)`
  after a successful `realloc`), and `ptr` must belong to the same allocator.

## 4. OOM Signaling & `realloc` Safety (`D111`)

- **Null Return & `handle_alloc_error`**: Returning a null pointer from `alloc`,
  `alloc_zeroed`, or `realloc` signals memory exhaustion or unsupported
  alignment/size. Callers aborting on OOM should invoke
  `std::alloc::handle_alloc_error(layout)` rather than `panic!`, because
  panicking may itself attempt heap allocation and recurse.
- **Non-Destructive Failed `realloc`**: If `realloc` returns null, the original
  allocation at `ptr` MUST remain valid and untouched; callers must not
  overwrite their sole owning pointer before checking for null.
- **Re-Entrancy Caution**: Custom `#[global_allocator]` implementations must
  avoid calling formatting, logging, or `std` routines that allocate internally
  to prevent infinite recursion or lock-reentrancy deadlocks.

## 5. Primary References

- Rust Standard Library -- `std::alloc::GlobalAlloc`:
  https://doc.rust-lang.org/std/alloc/trait.GlobalAlloc.html
- Rust Standard Library -- `std::alloc::Layout`:
  https://doc.rust-lang.org/std/alloc/struct.Layout.html
