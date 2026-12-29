# Research Supplement: Rust Dynamically Sized Types (`DSTs`), Wide Pointers & Unsizing Coercions

- **Batch**: `21513-b95` (`code-producer-seat`)
- **Track / Cells**: Track D (`D124`-`D126`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Rust's Dynamically Sized Types (DSTs) and wide-pointer representation from [Exotically Sized Types -- The Rustonomicon](https://doc.rust-lang.org/nomicon/exotic-sizes.html) and [Type Layout -- The Rust Reference](https://doc.rust-lang.org/reference/type-layout.html). It documents `Sized` vs `?Sized`, slice vs trait-object wide-pointer metadata, custom DST structs with trailing `?Sized` fields, and runtime size/alignment inspection via `size_of_val` and `align_of_val`.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `Sized` vs Dynamically Sized Types (`DSTs`)

Types whose values all share a statically known size and alignment implement the `Sized` marker trait (and support `std::mem::size_of::<T>()` and `align_of::<T>()`). Types that do **not** implement `Sized` are **Dynamically Sized Types (DSTs)** -- their size and/or alignment is only known at runtime via `size_of_val(&x)` and `align_of_val(&x)`.

Because stack frames and by-value moves require statically known size, DSTs can **only** be manipulated behind a pointer (`&T`, `&mut T`, `Box<T>`, `Arc<T>`, `*const T`, `*mut T`), which becomes a **wide pointer** (data pointer + runtime metadata):

- **Slices (`[T]`, `str`)**: Metadata is the **element count** (`usize`). Total runtime byte size is `size_of::<T>() * len`, while alignment is statically `align_of::<T>()`.
- **Trait Objects (`dyn MyTrait`)**: Metadata is a **vtable pointer** containing method pointers plus the concrete type's runtime size, alignment, and drop glue.

### 2.2 Custom DST Structs & Unsizing Coercions

A struct may embed at most **one** DST directly, and **only as its final field** (which makes the enclosing struct itself a DST):

```rust
struct MySuperSliceable<T: ?Sized> {
    info: u32,
    data: T,
}
```

- **Construction via Unsizing Coercion**: A non-generic custom DST (`struct S { info: u32, data: [u8] }`) cannot be constructed directly in safe Rust. Making the trailing field generic (`T: ?Sized`) allows constructing a concrete `Sized` value (for example, `MySuperSliceable<[u8; 4]>`) behind a pointer (`&`, `Box`, `Arc`) and coercing it into `MySuperSliceable<[u8]>` via Rust's unsizing coercion.

### 2.3 FFI & Layout Caveats

- **Wide Pointers Are Not C Pointers**: `*const [T]` and `*const dyn Trait` are twice the width of a thin pointer and do **not** have a guaranteed C ABI layout; across `extern "C"` boundaries, decompose slices into `(ptr: *const T, len: usize)` explicitly.
- **Generic Default Bound**: Generic type parameters in Rust implicitly carry `T: Sized`; library functions accepting `&[T]`, `&str`, or `&dyn Trait` via generic `T` must opt out with `T: ?Sized`.

## 3. Engineering Guardrails

| Hazard                                            | Root Cause                                                           | Guardrail                                                                                                        |
| ------------------------------------------------- | -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Generic helper rejects `&str` or `&[u8]`          | Implicit `T: Sized` bound on generic parameter `T`                   | Relax bounds to `T: ?Sized` whenever `T` is only handled behind references or smart pointers                     |
| Unconstructible custom DST struct                 | Hardcoding `[u8]` as the final field without a `T: ?Sized` parameter | Parameterize the trailing field with `T: ?Sized` so callers can construct a `Sized` array/type and unsize-coerce |
| Undefined ABI passing `&[u8]` across `extern "C"` | Wide pointer layout is unspecified in `repr(Rust)`                   | Pass explicit `(ptr, len)` thin-pointer pairs across FFI boundaries                                              |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Exotically Sized Types -- The Rustonomicon](https://doc.rust-lang.org/nomicon/exotic-sizes.html)
- [Type Layout -- The Rust Reference](https://doc.rust-lang.org/reference/type-layout.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Generic helper rejects `&str` or `&[u8]` | Implicit `T: Sized` bound on generic parameter `T` | Relax bounds to `T: ?Sized` whenever `T` is only handled behind references or smart pointers |
  | Unconstructible custom DST struct | Hardcoding `[u8]` as the final field without a `T: ?Sized` parameter | Parameterize the trailing field with `T: ?Sized` so callers can construct a `Sized` array/type and unsize-coerce |
  | Undefined ABI passing `&[u8]` across `extern "C"` | Wide pointer layout is unspecified in `repr(Rust)` | Pass explicit `(ptr, len)` thin-pointer pairs across FFI boundaries |
