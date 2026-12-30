# Research Supplement: Rust Reference -- Slice Types (`[T]`)

- **Batch**: `21513-b575` (`code-producer-seat`)
- **Track / Items**: Track D (`D763-D765`)
- **Primary Sources**:
  - The Rust Reference, Section 10.1.8: Slice types -- https://doc.rust-lang.org/reference/types/slice.html
  - The Rust Reference, Syntax index -- https://doc.rust-lang.org/reference/syntax-index.html
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Core Semantics of `[T]`

A slice in Rust is a dynamically sized type (DST) representing a view into a contiguous sequence of elements of type `T`, written `[T]`. Because the element count is not part of the static type `[T]` (unlike fixed-length array types `[T; N]`), `[T]` does not implement `Sized` and cannot be held directly by value in ordinary local bindings or function parameters without indirection.

In Rust's type grammar, `[Type]` denotes a slice type, distinct from `[Type; len]` (array types) and `(Type, ...)` (tuple types). Generic parameters that accept slice types explicitly relax the implicit `Sized` bound via `T: ?Sized`.

## 2. Pointer Indirection and Ownership Forms

Slice types are generally accessed through pointer types that carry both a data pointer and a runtime length (`usize`) as wide ("fat") pointer metadata:

- **`&[T]` (shared slice)**: Often referred to simply as a "slice". It borrows a view into contiguous `T` elements without owning the underlying storage, enabling zero-copy sub-slicing via range indexing (e.g., `&arr[..]`).
- **`&mut [T]` (mutable slice)**: Provides exclusive, mutable access to the elements of the underlying sequence without transferring ownership of the backing allocation.
- **`Box<[T]>` (boxed slice)**: Owns a heap-allocated contiguous sequence of `T` elements with a fixed runtime length (no separate capacity word as in `Vec<T>`).

Unsized slice types can also appear as the final field of a custom DST struct (`struct Wrapper { header: u32, data: [u8] }`), which itself becomes dynamically sized and is constructed via unsized coercion from a fixed-size array tail.

## 3. Coercion, Aliasing, and Layout Invariants

Coercing a reference to a fixed-length array `&[T; N]` into `&[T]` erases the compile-time length `N` into runtime pointer metadata while keeping the underlying memory layout identical (contiguous elements of `T` with `align_of::<T>()` alignment and `N * size_of::<T>()` total byte length). This permits uniform APIs over arrays, vectors, and sub-ranges without copying data.

Because `&[T]` and `&mut [T]` obey Rust's aliasing rules at the slice level, splitting a mutable slice into disjoint sub-slices (e.g., `split_at_mut`) preserves non-overlapping exclusivity guarantees across independent partitions.

## 4. Specification & Compiler-Contract Takeaways

1. **Separating Static vs. Runtime Cardinality**: Spec-generation models should distinguish fixed-cardinality sequences (`[T; N]`) from dynamically sized views (`[T]`) and explicitly record `?Sized` bounds wherever unsized views are permitted.
2. **Metadata Propagation**: Any ABI or FFI boundary specification touching `[T]` must model wide pointers explicitly as `(data_ptr, len)` pairs rather than single thin pointers, or require explicit `(*const T, usize)` decomposition across C boundaries.
3. **Zero-Copy Slicing Guarantees**: Documenting ownership (`Box<[T]>`) separately from borrowed views (`&[T]` / `&mut [T]`) clarifies lifetime and mutation boundaries without implying allocation.
