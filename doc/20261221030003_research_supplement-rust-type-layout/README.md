# Research Supplement: The Rust Reference -- Type Layout

- **Batch**: `21513-b471` (`offset-producer-seat`, Track D, cells `D625-D627`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Type layout_ (`https://doc.rust-lang.org/reference/type-layout.html`)
- **Supporting Reference**: The Rust Reference, _Glossary_ (`https://doc.rust-lang.org/reference/glossary.html`)

## 1. Fundamental Layout Properties

Every Rust type has two core layout properties: **size** (in bytes) and **alignment** (in bytes, always a power of two and at least 1).

- For any `Sized` type, the size is always a multiple of its alignment, ensuring that contiguous elements in an array `[T; N]` or slice `[T]` are each properly aligned at stride `size_of::<T>()`.
- **Zero-Sized Types (ZSTs)**: Types such as `()`, empty structs/arrays `[T; 0]`, or structs whose fields are all ZSTs have size 0 and alignment equal to the maximum alignment of their fields (or 1 if none).
- **Dynamically Sized Types (DSTs)**: Slices `[T]`, trait objects `dyn Trait`, and structs whose final field is a DST have size and alignment determined dynamically via pointer metadata (length for slices, vtable pointer for trait objects).

## 2. Standard Representations

Rust controls field ordering, padding, discriminant layout, and ABI compatibility through `#[repr(...)]` attributes:

1. **`#[repr(Rust)]` (Default Representation)**:
   - Makes **no** general guarantees about field order, padding, or niche optimization across compiler versions or builds.
   - Allows the compiler to reorder fields to minimize padding and apply niche optimizations (such as `Option<NonNull<T>>` having the same size as `*mut T`).
   - Guarantees only basic properties: alignment is at least the maximum field alignment, size is a multiple of alignment, and non-overlapping fields do not alias.
2. **`#[repr(C)]`**:
   - Designed for C FFI interoperability and predictable layout.
   - **Structs**: Fields are laid out in declaration order using the target platform's C struct ABI rules (each field aligned to its alignment, tail padding added so total size is a multiple of struct alignment).
   - **Unions**: Size is the maximum size of any field rounded up to the maximum alignment of all fields; all fields start at offset 0.
   - **Fieldless enums**: Represented as the target platform's C `enum` integer type (often `c_int` or `c_uint`, platform-dependent).
   - **Enums with fields**: Represented as a `#[repr(C)]` struct containing a tag (fieldless `#[repr(C)]` enum) and a `#[repr(C)]` union of `#[repr(C)]` structs for the fields of each variant that has fields.
3. **Primitive Representations (`#[repr(u8)]`, `#[repr(i32)]`, `#[repr(isize)]`, etc.)**:
   - Allowed on enums to fix the discriminant integer type explicitly.
   - Can be combined with `#[repr(C)]` on enums with fields (`#[repr(C, u8)]`) to specify both C-compatible tagged-union layout and the exact discriminant width.
4. **`#[repr(transparent)]`**:
   - Allowed on structs and single-variant enums that have **at most one** non-zero-sized field with non-trivial alignment (1-ZSTs with alignment 1 may also be present).
   - Guarantees that the composite type has the exact same layout and function-call ABI as that single non-ZST field (or as a 1-ZST if all fields are 1-ZSTs).

## 3. Alignment Modifiers: `#[repr(align(N))]` and `#[repr(packed(N))]`

- **`#[repr(align(N))]`**: Raises the type's minimum alignment to `N` (where `N` is a power of two up to `2^29`). Cannot lower alignment below the natural alignment of its fields.
- **`#[repr(packed)]` / `#[repr(packed(N))]`**: Lowers the alignment of the type and its fields to at most `N` (default `N = 1`), removing inter-field and tail padding.
  - Because fields in a packed struct may be unaligned, taking a safe reference (`&T` or `&mut T`) to a potentially unaligned field is prohibited (or UB if forged via raw pointers); callers must copy/read via `ptr::read_unaligned` or value copies.
- **`align` and `packed` cannot be combined** on the same type definition, and `#[repr(transparent)]` cannot be combined with `align` or `packed` or `C`.

## 4. Relevance to Specification and Rust Verification

For `developing-today/code` Rust library/FFI specs and unsafe-code audits:

- Any FFI boundary struct or tagged enum exchanged with C/WASM must carry `#[repr(C)]` (or `#[repr(transparent)]` for newtype wrappers) rather than relying on `#[repr(Rust)]`.
- Unsafe transmutations or pointer casts must verify both `size_of` and `align_of` invariants and respect packed-field reference restrictions.
