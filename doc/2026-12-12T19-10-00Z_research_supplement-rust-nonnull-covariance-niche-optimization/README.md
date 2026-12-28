# Track D Supplement (D97-D99): Rust NonNull<T> Covariance, Niche Optimization & Aliasing Rules

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language & Memory/Type Semantics) -- `D97`, `D98`, `D99`
- **Created**: 2026-12-12T19:10:00Z

## 1. Scope & Motivation

`std::ptr::NonNull<T>` is a `*mut T` wrapper carrying two key type-system
properties: its pointer value is guaranteed **non-null** (enabling null-pointer
niche optimization) and it is **covariant** over `T` (unlike `*mut T`, which
is invariant). It is the standard building block for `Box`, `Vec`, `Rc`,
`Arc`, and FFI handle wrappers, but its extra guarantees introduce subtle
soundness obligations in unsafe code.

## 2. Layout, Niche Optimization & Variance (`D97`)

| Property                      | `*mut T`                              | `NonNull<T>`                                                                                                |
| ----------------------------- | ------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| **Null Allowed?**             | Yes                                   | **No** (constructing a null `NonNull<T>` via `new_unchecked` is immediate UB even if never dereferenced)    |
| **Option Size (`Option<P>`)** | `2 * size_of::<*mut T>()` (needs tag) | **`size_of::<*mut T>()`** (null bit pattern used as `None` niche; FFI ABI-compatible with `*mut T`)         |
| **Variance over `T`**         | Invariant                             | **Covariant** (matches safe owning/shared containers like `Box<T>` and `Vec<T>`)                            |
| **Dangling Allowed?**         | Yes (if not dereferenced)             | Yes (`NonNull::dangling()` creates a well-aligned, non-null dangling pointer for ZSTs or empty collections) |

- **Restoring Invariance When Needed**: If a custom type stores `NonNull<T>`
  and exposes interior mutation of `T` through a shared reference (where
  covariance could shorten a lifetime unsoundly), add a marker field such as
  `PhantomData<Cell<T>>` or `PhantomData<&'a mut T>` to make the struct
  invariant over `T`.

## 3. Shared-Reference Provenance & Aliasing Hazards (`D98`)

- **`From<&T>` Does Not Grant Write Permission**: `NonNull<T>` implements
  `From<&T>`, which yields a `NonNull<T>` whose underlying pointer is
  `*mut T`-typed. Mutating through a `NonNull<T>` derived from `&T` (or
  calling `as_mut()`) is **undefined behavior** unless the target resides
  inside an `UnsafeCell<T>`.
- **`as_ref()` / `as_mut()` Safety Preconditions**: Non-nullity alone does
  _not_ imply alignment, liveness, validity, or exclusive access. Calling
  `as_ref()` or `as_mut()` requires the same full safety proof as dereferencing
  a raw pointer (`*const T` / `*mut T`).

## 4. Operational Best Practices (`D99`)

- **Use `Option<NonNull<T>>` Across C FFI**: Represent nullable C pointers as
  `Option<NonNull<T>>` in `extern "C"` signatures -- it is guaranteed
  ABI-compatible with `*mut T` while forcing callers to check for `None` before
  use.
- **Use `NonNull::dangling()` for Lazy Allocation**: Initialize empty
  containers (like `Vec::new()`) and ZST allocations with `NonNull::dangling()`
  so the pointer is always non-null and properly aligned without calling the
  global allocator.

## 5. Primary References

- Rust Standard Library Documentation -- `std::ptr::NonNull`:
  https://doc.rust-lang.org/std/ptr/struct.NonNull.html
  | Property | `*mut T` | `NonNull<T>` |
  | --- | --- | --- |
  | **Null Allowed?** | Yes | **No** (constructing a null `NonNull<T>` via `new_unchecked` is immediate UB even if never dereferenced) |
  | **Option Size (`Option<P>`)** | `2 * size_of::<*mut T>()` (needs tag) | **`size_of::<*mut T>()`** (null bit pattern used as `None` niche; FFI ABI-compatible with `*mut T`) |
  | **Variance over `T`** | Invariant | **Covariant** (matches safe owning/shared containers like `Box<T>` and `Vec<T>`) |
  | **Dangling Allowed?** | Yes (if not dereferenced) | Yes (`NonNull::dangling()` creates a well-aligned, non-null dangling pointer for ZSTs or empty collections) |
  _not_ imply alignment, liveness, validity, or exclusive access. Calling
