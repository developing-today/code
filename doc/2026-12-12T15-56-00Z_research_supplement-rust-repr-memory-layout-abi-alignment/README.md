# Track D Supplement (D88-D90): Rust #[repr(...)] Type Layout, FFI ABI & Alignment Safety

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language, Memory Safety & Systems Internals) -- `D88`, `D89`, `D90`
- **Created**: 2026-12-12T15:56:00Z

## 1. Scope & Motivation

By default, Rust uses `#[repr(Rust)]`, which gives `rustc` freedom to reorder
struct fields, insert arbitrary padding, and optimize enum niches across
compiler versions. That freedom improves memory density for pure Rust code, but
makes `#[repr(Rust)]` **unsound** to pass directly across C FFI boundaries or
reinterpret as raw wire structs. Choosing the exact `#[repr(...)]` modifier --
and avoiding unaligned-reference UB on `#[repr(packed)]` -- is essential for
FFI, kernel/hardware interfaces, and zero-copy deserialization.

## 2. Standard `#[repr(...)]` Attributes & Guarantees (`D88`)

| Attribute                                | Layout & ABI Guarantee                                                                                                                                | Primary Use Case                                                                                             |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| **`#[repr(Rust)]`** (default)            | No field-order guarantee; compiler may reorder fields and apply niche optimization (`Option<NonNull<T>>`)                                             | Normal Rust types that never cross FFI or raw byte casts                                                     |
| **`#[repr(C)]`**                         | Fields laid out in declaration order matching the target platform's C ABI padding and alignment                                                       | C FFI structs/unions and tagged enums (`#[repr(C)]` or `#[repr(C, u8)]` for predictable tag + payload union) |
| **`#[repr(transparent)]`**               | Single non-zero-sized field (plus any number of 1-aligned ZSTs like `PhantomData`) has **identical** layout and function-call ABI to that inner field | Zero-cost newtypes passed across `extern "C"` FFI boundaries                                                 |
| **`#[repr(u8)]` / `#[repr(i32)]` / ...** | Fixes enum discriminant integer type and size                                                                                                         | FFI status codes, wire discriminants, and compact tag layouts                                                |
| **`#[repr(align(N))]`**                  | Raises minimum alignment to power-of-two `N` (combinable with `#[repr(C, align(8))]`)                                                                 | Cache-line padding (`align(64)` / `align(128)`) to prevent false sharing, or SIMD/DMA alignment              |
| **`#[repr(packed(N))]`**                 | Lowers alignment to at most `N` (default `1`), removing inter-field padding                                                                           | Matching unaligned binary/network headers (with strict unaligned-access rules below)                         |

## 3. `#[repr(packed)]` Unaligned-Reference Hazard (`D89`)

- **Creating a Reference to an Unaligned Field Is Immediate UB**: In Rust,
  every `&T` and `&mut T` MUST be aligned to `align_of::<T>()`. Taking `&s.field`
  on a `#[repr(packed)]` struct where `field` has alignment `> 1` is Undefined
  Behavior (rejected by the `unaligned_references` hard error in modern Rust).
- **Safe Access Patterns**:
  - Copy `Copy` fields by value (`let x = s.field;`) rather than borrowing them.
  - Use `std::ptr::addr_of!(s.field)` + `std::ptr::read_unaligned` /
    `write_unaligned` for raw pointer reads/writes.
  - Avoid `#[derive(Debug, PartialEq)]` on `#[repr(packed)]` structs unless
    verified safe, as derived impls take references to fields.

## 4. FFI & Zero-Copy Audit Checklist (`D90`)

- **Use `#[repr(transparent)]` for FFI Newtypes**: Wrapping a `u32` handle or
  `*mut c_void` in `#[repr(C)]` instead of `#[repr(transparent)]` can change
  register-vs-stack calling conventions on some ABIs; `#[repr(transparent)]`
  guarantees identical ABI to the inner type.
- **Zero-Copy Parsing Prefers Byte Slices Over `#[repr(packed)]`**: For network
  packets and disk formats, prefer explicit little/big-endian slice readers or
  checked crates (`zerocopy` / `bytemuck`) over `transmute` into packed structs
  to avoid endianness bugs and uninitialized padding-byte UB.

## 5. Primary References

- The Rust Reference -- Type Layout (`#[repr(C)]`, `#[repr(transparent)]`, `#[repr(packed(N))]`, `#[repr(align(N))]`):
  https://doc.rust-lang.org/reference/type-layout.html
