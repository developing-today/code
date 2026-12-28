# Research Supplement: FlatBuffers Binary Wire Format (`vtable`, `uoffset_t`, Alignment & Verifier)

- **Batch**: `21513-b149` (`code-producer-seat`)
- **Track / Cells**: Track C (`C196`-`C198`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement documents the binary layout and safety invariants of [FlatBuffers](https://flatbuffers.dev/) ([FlatBuffers Internals](https://flatbuffers.dev/internals/), [FlatBuffers Binary Format Specification](https://github.com/dvidelabs/flatcc/blob/master/doc/binary-format.md)), contrasting zero-copy access via `vtable` indirection and `uoffset_t` offsets with schema evolution rules and mandatory verification of untrusted buffers.

## 2. Core Binary Primitives and Endianness (`C196`)

- **Little-endian, self-aligned scalars**: All numeric primitives (`uint8`..`uint64`, two's-complement `int8`..`int64`, IEEE-754 `float32`/`float64`) are stored in little-endian byte order and aligned to their own size (powers of two between 1 and 256, with natural maximum alignment 8 bytes unless explicitly forced in the schema).
- **Relative offsets (`uoffset_t` / `soffset_t`)**:
  - Offset 0 of the buffer stores a 4-byte unsigned `uoffset_t` pointing to the root table.
  - References to sub-tables, vectors, and null-terminated UTF-8 strings use 4-byte `uoffset_t` offsets relative to the offset field's own address (meaning referenced sub-elements always appear later in the buffer).
  - Each table begins with a 4-byte signed `soffset_t` pointing to its `vtable` (which may precede or follow the table and may be shared across tables with identical layouts).
- **Booleans**: Writers store `1` (`true`) or `0` (`false`), while readers treat any non-zero byte as `true`.
- **No self-describing type/version header**: FlatBuffers omits wire-level schema/format identification by design; readers must know the root type out-of-band (or wrap payloads in a union/envelope).

## 3. Tables vs. Structs and Schema Evolution (`C197`)

| Construct | Layout Mutability                                                                      | Presence / Defaults                                                                                            | Storage                                                                                            |
| --------- | -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `table`   | Evolvable (new fields appended at end of vtable; old fields deprecated, never deleted) | Optional; omitted scalars return schema default (or `0`), omitted strings/vectors/tables/structs return `null` | Referenced via `uoffset_t`; field offsets looked up through 16-bit `voffset_t` entries in `vtable` |
| `struct`  | Fixed binary layout (cannot add/remove/reorder fields without breaking compatibility)  | All fields always present inline; cannot be empty; cannot reference itself                                     | Stored in-place inside parent table or contiguously in a vector                                    |

- **Non-canonical layout**: Because fields in a table may be serialized in any physical order (for alignment packing) and vtables may be deduplicated, two valid FlatBuffers encoders can produce different byte sequences for identical logical data. Never hash raw FlatBuffer bytes for semantic equality.

## 4. Untrusted Buffer Verification Invariants (`C198`)

Because zero-copy readers dereference offsets directly into memory without an unpacking pass, reading an unverified FlatBuffer from an untrusted source causes out-of-bounds reads, misaligned loads, or pointer-aliasing DoS (DAG/overlapping-table amplification). A compliant verifier MUST check:

1. **Buffer bounds**: Root offset, every `vtable`, table end, vector end, and string end (including the trailing `0x00` terminator) lie strictly within the buffer length.
2. **Alignment**: Every table field (scalar, struct, offset) is aligned relative to the buffer start according to its declared alignment.
3. **Table bounds**: No `vtable` field offset extends past the table's declared size in the `vtable`.
4. **Union consistency**: If a union's type discriminant is `NONE`, its value offset MUST be absent; if non-`NONE` and known, the referenced table MUST be verified.
5. **Depth & table-count limits**: Enforce maximum nesting depth and total visited-table/byte budgets to prevent exponential DAG traversal amplification.

## 5. Actionable Engineering & Lint Takeaways

1. **Require verifier invocation before `root_as_*` on untrusted bytes**: Flag any use of unchecked `root_as_*_unchecked` on network, IPC, or disk inputs.
2. **Forbid raw-byte hashing or equality on FlatBuffers**: Because field packing order and vtable deduplication are implementation-defined, compare decoded logical fields or canonicalize before signing/hashing.
3. **Freeze `struct` definitions**: Treat any schema change to a FlatBuffers `struct` (unlike a `table`) as a breaking wire-format change in CI schema-compatibility checks.

## 6. References

- [FlatBuffers Official Documentation](https://flatbuffers.dev/)
- [FlatBuffers Internals](https://flatbuffers.dev/internals/)
- [dvidelabs/flatcc: FlatBuffers Binary Format Specification](https://github.com/dvidelabs/flatcc/blob/master/doc/binary-format.md)
  | Construct | Layout Mutability | Presence / Defaults | Storage |
  | --- | --- | --- | --- |
  | `table` | Evolvable (new fields appended at end of vtable; old fields deprecated, never deleted) | Optional; omitted scalars return schema default (or `0`), omitted strings/vectors/tables/structs return `null` | Referenced via `uoffset_t`; field offsets looked up through 16-bit `voffset_t` entries in `vtable` |
  | `struct` | Fixed binary layout (cannot add/remove/reorder fields without breaking compatibility) | All fields always present inline; cannot be empty; cannot reference itself | Stored in-place inside parent table or contiguously in a vector |
