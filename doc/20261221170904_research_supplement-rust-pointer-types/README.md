# Research Supplement: Rust Reference -- Pointer Types

- **Batch**: `21513-b500` (`code-producer-seat`, Track D `D664-D666`)
- **Primary Sources**:
  - _The Rust Reference -- Pointer types_ (`[type.pointer]`, [doc.rust-lang.org/reference/types/pointer.html](https://doc.rust-lang.org/reference/types/pointer.html)).
  - _The Rust Reference -- Types_ (`[type]`, [doc.rust-lang.org/reference/types.html](https://doc.rust-lang.org/reference/types.html)).
- **Related Reference**: Function pointer types (`fn(...) -> ...`) are covered separately in the `rust-function-pointer-types` supplement.

## 1. Pointer Type Taxonomy

In Rust, all pointers are explicit first-class values (`[type.pointer.intro]`). Aside from function pointers and smart pointer library types (`Box<T>`, `Rc<T>`, `Arc<T>`), the core language defines two primitive pointer categories: **references** and **raw pointers**.

### 1.1 References (`&T` and `&mut T`)

- **Shared references (`&'a T`)**: Point to data owned by another value and allow arbitrary simultaneous shared readers. Underlying data may not be mutated through `&T` unless wrapped in `UnsafeCell<T>` (interior mutability). Shared references implement `Copy`.
- **Mutable references (`&'a mut T`)**: Guarantee exclusive access to the pointee for the duration of lifetime `'a`. Mutable references are NOT `Copy` (they move, or reborrow implicitly at call sites), preventing aliasing mutable references in safe Rust.
- **Validity invariants**: Every reference must at all times be non-null, properly aligned for `T`, and point to a valid, initialized value of type `T` (unless `T` is uninhabited, in which case creating a reference is immediate UB).

### 1.2 Raw Pointers (`*const T` and `*mut T`)

- Raw pointers carry no lifetime parameter and no automatic safety or aliasing guarantees.
- They may be null, dangling, unaligned, or alias arbitrarily, and creating or copying a raw pointer is allowed in safe Rust.
- **Dereferencing** a raw pointer (`*ptr`) requires an `unsafe` block; the programmer must uphold alignment, non-nullness, initialization, and Rust's aliasing model (Stacked Borrows / Tree Borrows) at the point of dereference.
- Coercions: `&T` coerces implicitly to `*const T`, and `&mut T` coerces implicitly to `*mut T` (and `*const T`), whereas turning a raw pointer back into a reference requires `unsafe` (`&*ptr` or `&mut *ptr`).

## 2. Thin vs. Wide (Fat) Pointer Representation

The memory layout of both references and raw pointers depends on whether the pointee `T` is `Sized`:

- **Thin pointers (`T: Sized`)**: Single pointer-sized word (`size_of::<usize>()`), holding only the data address.
- **Wide pointers (`T: ?Sized`, dynamically sized types)**: Two pointer-sized words containing the data address plus type-specific metadata:
  - For slices (`&[U]`, `&str`, `*const [U]`): `(data_ptr, length_in_elements)`.
  - For trait objects (`&dyn Trait`, `*mut dyn Trait`): `(data_ptr, vtable_ptr)`.

Because `Option<&T>` and `Option<&mut T>` rely on the non-null niche invariant of references, `size_of::<Option<&T>>() == size_of::<&T>()`. Raw pointers (`*const T`, `*mut T`) may be null and therefore do NOT have a null niche (`Option<*const T>` is larger than `*const T`; use `core::ptr::NonNull<T>` when niche optimization is needed).

## 3. Pointer Provenance and FFI Best Practices

- Prefer `core::ptr::addr_of!` / `addr_of_mut!` (or `&raw const` / `&raw mut` syntax) when forming raw pointers to unaligned or uninitialized fields (e.g., `#[repr(packed)]` structs or `MaybeUninit<T>`), avoiding intermediate references that would violate reference validity invariants.
- Preserve pointer provenance when performing pointer arithmetic: use `.add()`, `.wrapping_add()`, `.byte_add()`, or strict-provenance APIs (`.addr()`, `.with_addr()`) rather than round-tripping pointers through `usize` casts.

## 4. References

1. _The Rust Reference -- Pointer types_: https://doc.rust-lang.org/reference/types/pointer.html
2. _The Rust Reference -- Types_: https://doc.rust-lang.org/reference/types.html
