# The Rust Reference: Unions (Field Restrictions, `ManuallyDrop`, Unsafe Reads, and Pattern Matching)

- **Batch**: `21513-b320` (`code-producer-seat`)
- **Track / Cells**: Track D (`D424`-`D426`)
- **Primary Source**: https://doc.rust-lang.org/reference/items/unions.html
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Core Semantics: No Active Field

A Rust `union` shares the same memory storage across all of its fields (sized to at least the largest field, aligned to the maximum alignment of its fields). Crucially, the Rust Reference specifies that **unions have no notion of an "active field"**:

- Creating a union initializes exactly one named field using struct-like syntax (`MyUnion { f1: 1 }`).
- Because the compiler does not store a discriminant tag, Rust cannot statically know which field's representation is currently valid in memory.

## 2. Field Type Restrictions and `ManuallyDrop<T>`

Because Rust cannot determine which field to run destructors on when a union value is dropped or overwritten, union fields are restricted to types that do not need implicit drop glue:

- Types implementing `Copy`
- Shared and mutable references (`&T`, `&mut T`)
- `ManuallyDrop<T>` (for arbitrary `T`, including non-`Copy` types with custom `Drop` implementations)
- Tuples and arrays containing only allowed union field types

A union itself does not automatically drop its fields; callers managing `ManuallyDrop<T>` fields must explicitly invoke `ManuallyDrop::drop` or `ManuallyDrop::into_inner` when appropriate (or implement `Drop` on a safe wrapper struct that tracks the active variant externally).

## 3. Reading, Writing, References, and Pattern Matching

| Operation                                                   | Safety Requirement                                                    | Rationale                                                                                                                |
| ----------------------------------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Constructing a union (`U { f1: v }`)                        | Safe                                                                  | Initializes a single field cleanly                                                                                       |
| Writing to a field (`u.f1 = v`)                             | Safe (for `Copy` / `ManuallyDrop` fields)                             | Overwrites storage without running drop glue                                                                             |
| Reading a field (`u.f1`)                                    | `unsafe`                                                              | Interpreting bytes as an invalid bit pattern for `f1`'s type is undefined behavior                                       |
| Pattern matching on a union (`match u { U { f1 } => ... }`) | `unsafe`                                                              | Extracts/inspects field bytes just like a field read                                                                     |
| Borrowing a union field (`&u.f1`, `&mut u.f1`)              | Safe to create reference / `unsafe` to read; borrows the entire union | Borrow checker treats all fields as aliasing the whole union, preventing simultaneous mutable borrows of distinct fields |

## 4. Idiomatic Safe Wrappers

The Rust Reference notes that code using unions commonly encapsulates the `union` inside a private representation paired with a safe wrapper (such as a tagged struct or FFI boundary abstraction) that enforces validity invariants before performing `unsafe` field reads.

## 5. Verification Checklist (Static Audit)

- Confirm unions have no notion of an "active field" and require `unsafe` for field reads and pattern matching.
- Confirm `ManuallyDrop<T>` enables arbitrary non-`Copy` types inside union fields without automatic drop glue.
- Confirm field borrows alias the entire union under the borrow checker.
