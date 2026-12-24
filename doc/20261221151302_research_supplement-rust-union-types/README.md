# Rust Reference: Union Types Research Supplement

- **Batch**: `21513-b496` (`code-producer-seat`)
- **Track / Cells**: Track D (`D658-D660`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The Rust Reference -- Union types](https://doc.rust-lang.org/reference/types/union.html) and [Unions](https://doc.rust-lang.org/reference/items/unions.html)

## 1. Storage Model & Field Restrictions

A Rust `union` declaration mirrors `struct` syntax (`union MyUnion { f1: u32, f2: f32 }`) but lays out all fields over **shared storage** whose size is determined by the largest field (plus alignment padding) and whose alignment is the maximum alignment of its fields.

- **No active-field tracking**: Unlike Rust `enum`s, a `union` carries no discriminant tag and has no language-level concept of an "active field."
- **Field type restrictions**: Union fields are restricted to types that do not need automatic drop glue (such as `Copy` types, references, and `ManuallyDrop<T>`), ensuring overwriting or dropping a union never silently invokes a destructor on an uninitialized variant. A `union` itself may still manually implement `Drop`.
- **Non-empty requirement**: Fieldless unions are rejected by the compiler (except transiently in macros before expansion).

## 2. Safety & Validity Invariants

- **Safe construction and writes (for `Copy` / `ManuallyDrop` fields)**: Initializing a union (`MyUnion { f1: 1 }`) writes the chosen field's representation into shared storage.
- **Unsafe reads and pattern matching**: Every field read (`unsafe { u.f1 }`) and pattern match on a union requires an `unsafe` block because the programmer is solely responsible for ensuring the underlying bytes form a valid value of the target field's type (reading byte `3` as `bool` is immediate Undefined Behavior).
- **Layout caveat (`#[repr(C)]`)**: Without `#[repr(C)]`, fields are not guaranteed to start at offset 0. For C FFI or byte-reinterpretation use cases, `#[repr(C)]` pins every field at offset 0.

## 3. Pattern-Matching Footgun for C-Style Tagged Unions

The Rust Reference explicitly warns that subpattern evaluation order is unspecified: in a single `match` arm matching both a tag and a union field, the compiler may read the union field _even when the tag does not match_, causing Undefined Behavior if the field's bit pattern is invalid for its type. Always match the tag first, then read the corresponding union field inside the branch body.

## 4. References

- The Rust Reference, Union types (`[type.union]`): https://doc.rust-lang.org/reference/types/union.html
- The Rust Reference, Unions (`[items.union]`): https://doc.rust-lang.org/reference/items/unions.html
