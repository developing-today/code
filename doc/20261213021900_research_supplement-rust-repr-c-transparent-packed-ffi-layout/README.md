# Research Supplement: Rust `#[repr(C)]`, `#[repr(transparent)]`, and `#[repr(packed)]` FFI Layout Rules

- **Batch**: `21513-b89` (`code-producer-seat`)
- **Track / Cells**: Track D (`D115`-`D117`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement distills Rust's normative data-layout representations from [The Rust Reference -- Type Layout](https://doc.rust-lang.org/beta/reference/type-layout.html) and [The Rustonomicon -- Other Reprs](https://doc.rust-lang.org/nomicon/other-reprs.html). It covers default `#[repr(Rust)]` non-guarantees, `#[repr(C)]` struct/union/enum rules, `#[repr(transparent)]` ABI equivalence, `#[repr(packed(N))]` unaligned-reference UB, and Cargo SemVer compatibility hazards.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Default `#[repr(Rust)]` vs `#[repr(C)]`

- **`#[repr(Rust)]` (Default)**: Makes only the minimal guarantees required for soundness: each field's offset is divisible by its alignment, and the composite type's alignment is at least the maximum alignment of its fields. Field order, padding, and exact size may change across compilations and compiler versions.
- **`#[repr(C)]` Structs and Unions**: Preserves declared field order, computes alignment as the maximum alignment of all fields (or `1` if empty), and inserts platform C ABI padding between fields and at the tail so `size_of` is a multiple of alignment. Note that `#[repr(C)]` is **not recursive**: a `#[repr(C)]` outer struct containing a `#[repr(Rust)]` inner struct does not change the inner struct's layout.
- **`#[repr(C)]` Enums & ZST / FFI Caveats**:
  - Zero-sized types (ZSTs) remain zero-sized in Rust even under `#[repr(C)]`, which differs from C++ empty classes (1 byte).
  - Fieldless `#[repr(C)]` enums adopt the target platform's default C enum size/signedness, **but** constructing an enum value whose integer discriminant does not match a declared Rust variant is immediate **Undefined Behavior (UB)** in Rust (unlike C/C++). For C-to-Rust FFI inputs, accept an explicit integer (`u32`/`c_int`) and validate via `TryFrom`.
  - `Option<T>` where `T` is an FFI-safe non-nullable pointer (`&T`, `&mut T`, `fn(...)`) is guaranteed to have the same layout and ABI as `T`.

### 2.2 `#[repr(transparent)]` (RFC 1758 / RFC 2645)

- Applicable to structs or single-variant enums containing **at most one non-zero-sized field** (plus any number of zero-sized fields such as `PhantomData<T>`).
- Guarantees identical **layout and function-call ABI** as that single non-ZST field, enabling sound `transmute` and `extern "C"` passing (e.g., `struct Meters(f32)` passes in the same floating-point register as `f32`, whereas a bare `#[repr(C)] struct Meters(f32)` may use struct-passing ABI conventions on some targets).
- Cannot be combined with `#[repr(C)]`, `#[repr(packed)]`, or `#[repr(align(N))]`.
- Public ABI contract: `#[repr(transparent)]` is only considered part of a crate's public ABI if the single field is `pub` or its transparency is explicitly documented in prose.

### 2.3 `#[repr(packed(N))]` and `#[repr(align(N))]`

- **`#[repr(packed)]`** (equivalent to `#[repr(packed(1))]`) lowers a struct or union's alignment to `N` (a power of 2), removing inter-field padding.
- **Unaligned Reference UB**: Creating a Rust reference (`&T` or `&mut T`) to a field of a `#[repr(packed)]` struct whose alignment exceeds `N` is **Undefined Behavior** (even if the reference is never dereferenced). Access packed fields via value copy (`let x = s.field;`) or raw pointers (`std::ptr::addr_of!(s.field)` + `read_unaligned` / `write_unaligned`).
- **SemVer Impact**: Per [The Cargo Book -- SemVer Compatibility](https://doc.rust-lang.org/cargo/reference/semver.html), adding `#[repr(transparent)]` to a default-repr struct is a **minor** change, whereas adding `#[repr(packed)]` is a **major breaking change** because existing downstream code taking references to fields immediately fails to compile or becomes unsound.

## 3. FFI & Layout Guardrails

| Scenario                                            | Recommended `repr`                                   | Key Soundness Check                                                                                  |
| --------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Passing composite structs across `extern "C"`       | `#[repr(C)]` on outer and **all** nested field types | Audit via `bindgen`/`cbindgen` and static `size_of`/`offset_of!` assertions                          |
| Newtype wrappers over C primitives / handles        | `#[repr(transparent)]`                               | Ensure exactly one non-ZST field; no `UnsafeCell` assumptions if nested in niche-optimized enums     |
| Wire headers / MMIO registers with unaligned fields | `#[repr(C, packed)]` or byte-slice decoding          | Never take `&s.field`; use `addr_of!` + `read_unaligned`, or prefer explicit `from_le_bytes` parsing |
| C enum values received from untrusted FFI           | Integer type (`c_int` / `u32`) + `TryFrom`           | Never transmute raw C integers directly into a Rust `enum`                                           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Type layout -- The Rust Reference](https://doc.rust-lang.org/beta/reference/type-layout.html)
- [Other reprs -- The Rustonomicon](https://doc.rust-lang.org/nomicon/other-reprs.html)
- [SemVer Compatibility -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/semver.html)
  | Scenario | Recommended `repr` | Key Soundness Check |
  | --- | --- | --- |
  | Passing composite structs across `extern "C"` | `#[repr(C)]` on outer and **all** nested field types | Audit via `bindgen`/`cbindgen` and static `size_of`/`offset_of!` assertions |
  | Newtype wrappers over C primitives / handles | `#[repr(transparent)]` | Ensure exactly one non-ZST field; no `UnsafeCell` assumptions if nested in niche-optimized enums |
  | Wire headers / MMIO registers with unaligned fields | `#[repr(C, packed)]` or byte-slice decoding | Never take `&s.field`; use `addr_of!` + `read_unaligned`, or prefer explicit `from_le_bytes` parsing |
  | C enum values received from untrusted FFI | Integer type (`c_int` / `u32`) + `TryFrom` | Never transmute raw C integers directly into a Rust `enum` |
