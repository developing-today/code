# Research Supplement: The Rust Reference -- Array Types (`[T; N]`)

- **Track / Cells**: Track D (`D652-D654`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _Array types -- The Rust Reference_, <https://doc.rust-lang.org/reference/types/array.html>
- **Related Reference Chapters**: _Types_ (<https://doc.rust-lang.org/reference/types.html>), _Slice types_ (<https://doc.rust-lang.org/reference/types/slice.html>)

## 1. Syntax & Static Length Semantics (`[type.array]`)

An array type is written `[T; N]` (`ArrayType -> [ Type ; Expression ]`), representing a **fixed-size, homogeneous sequence of `N` elements of type `T`**:

- The length expression `N` must be a **constant expression** evaluating to a `usize` at compile time (including `const` generic parameters `const N: usize`).
- Two array types `[T; N]` and `[T; M]` with `N != M` are distinct, incompatible types unless coerced to a dynamically sized slice `[T]` behind a pointer (`&[T]`, `&mut [T]`, `Box<[T]>`).
- Zero-length arrays `[T; 0]` are valid zero-sized types (ZSTs) with alignment equal to `align_of::<T>()`.

## 2. Memory Layout, Indexing & Coercions

- **Contiguous Layout**: `[T; N]` has size `N * size_of::<T>()` and alignment `align_of::<T>()`, with elements laid out contiguously in memory with no trailing padding beyond `T`'s own stride.
- **Unsized Coercion**: A reference or pointer to `[T; N]` automatically coerces to a fat pointer to slice `[T]` (attaching `N` as slice metadata), enabling all slice methods (`.iter()`, `.split_at()`, `.binary_search()`, etc.) via deref/unsized coercion without copying.
- **Bounds Checking**: Indexing `arr[i]` performs a runtime bounds check unless proven in-bounds by the optimizer (e.g., constant index or range-bounded loop); out-of-bounds access panics rather than causing undefined behavior.
- **Initialization & `Copy`**: The repeat expression `[expr; N]` requires `expr`'s type to implement `Copy` (unless `expr` is a `const` item/inline `const { ... }` block or `N == 0`/`N == 1`), whereas `core::array::from_fn` constructs arrays of non-`Copy` types without unsafe `MaybeUninit` boilerplate.

## 3. Engineering Takeaways for `developing-today/code`

- **Fixed-Capacity Stack Buffers**: Prefer `[T; N]` over `Vec<T>` for small, compile-time-bounded structures (e.g., bitboard coordinates, hash digests, fixed-arity protocol headers) to avoid heap allocation and guarantee contiguous cache-friendly layout.
- **Const-Generic APIs**: When accepting arbitrary array lengths in library functions, prefer `&[T]` if length is dynamic or `<const N: usize>` when exact length invariants must be enforced at compile time.
