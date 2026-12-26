# Rust `core::mem::offset_of!` (RFC 3308): Safe Compile-Time Field Offsets

- **Track / Matrix Cells**: Track D (`D358`-`D360`)
- **Batch**: `21513-b271` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [std::mem::offset_of -- Rust Standard Library Documentation](https://doc.rust-lang.org/beta/std/mem/macro.offset_of.html)
  - [RFC 3308: offset_of -- The Rust RFC Book](https://rust-lang.github.io/rfcs/3308-offset_of.html)

## 1. Motivation and Soundness Guarantee

Stabilized in Rust 1.77.0 from RFC 3308, `core::mem::offset_of!($Container, $fields)` computes the byte offset of a field from the start of `$Container` as a `usize` constant expression without requiring `unsafe` code, dummy stack allocations, or null-pointer dereferences. Prior third-party crates (`memoffset`, `bytemuck`) had to work around UB hazards or debug-mode stack allocations; the compiler-backed macro computes offsets directly during layout resolution and works in `const` contexts.

## 2. Supported Containers and Field Paths

- **Supported Container Types**: Structs (named or tuple structs), unions, and anonymous tuples (indexed by integer literals such as `0`, `1`).
- **Nested Field Projection**: Nested dot-separated paths (e.g., `offset_of!(NestedA, b.0)`) are supported on stable Rust.
- **Visibility Rules**: Both `$Container` and every traversed field along the path must be visible at the macro invocation site; unrelated sibling fields need not be visible.
- **Explicit Exclusions**: Array indexing (like C's `offsetof(T, arr[1].x)`) is not supported. Enum variant traversal (`offset_of_enum`) and trailing unsized slice field offsets (`offset_of_slice`) remain gated behind unstable nightly features.

## 3. Dynamically Sized Types (DSTs) and Layout Stability

| Case                                                                                 | Allowed in `offset_of!`?                        | Rationale                                                                                                      |
| ------------------------------------------------------------------------------------ | ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `Sized` field inside a `!Sized` container (e.g., `Struct<dyn Debug>`, field `a: u8`) | Yes                                             | The `Sized` prefix field has a statically fixed offset independent of tail metadata.                           |
| `!Sized` tail field (e.g., `b: dyn Debug`)                                           | No (`E0277`)                                    | Alignment of `dyn Trait` is only known dynamically from the vtable at runtime.                                 |
| `#[repr(C)]` struct field                                                            | Yes (stable ABI)                                | Field order and padding follow C layout rules.                                                                 |
| Default `#[repr(Rust)]` struct field                                                 | Yes (valid at compile time, layout unspecified) | Offsets may vary across compiler versions or generic monomorphizations (even for zero-sized `PhantomData<T>`). |

When computing the offset of a `!Sized` tail field at runtime, inspect a concrete pointer or reference using raw-borrow syntax and `byte_offset_from_unsigned` rather than `offset_of!`.

## 4. Practical Guidance for Systems Code

- Replace `memoffset::offset_of!` and manual pointer arithmetic with `core::mem::offset_of!` in FFI descriptors, vertex buffer layouts, intrusive linked lists, and `io_uring`/kernel ABI wrappers.
- Never hardcode or persist offsets computed on `#[repr(Rust)]` types across compilation units; require `#[repr(C)]` or `#[repr(transparent)]` whenever offsets cross FFI or serialization boundaries.
  | Case | Allowed in `offset_of!`? | Rationale |
  |---|---|---|
  | `Sized` field inside a `!Sized` container (e.g., `Struct<dyn Debug>`, field `a: u8`) | Yes | The `Sized` prefix field has a statically fixed offset independent of tail metadata. |
  | `!Sized` tail field (e.g., `b: dyn Debug`) | No (`E0277`) | Alignment of `dyn Trait` is only known dynamically from the vtable at runtime. |
  | `#[repr(C)]` struct field | Yes (stable ABI) | Field order and padding follow C layout rules. |
  | Default `#[repr(Rust)]` struct field | Yes (valid at compile time, layout unspecified) | Offsets may vary across compiler versions or generic monomorphizations (even for zero-sized `PhantomData<T>`). |
