# Research Supplement: Zero-Copy Binary Serialization and Schema Evolution (Track B: B37-B39)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track B (B37 Cap'n Proto canonical framing and pointer traversal limits, B38 FlatBuffers vtable forward/backward schema evolution, B39 Rust rkyv zero-copy archives and bytecheck validation boundaries)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID reads millions of journal entries, index pages, and RPC envelopes from mmap-backed local stores and network frames where heap-allocating deserialization (such as JSON or naive `serde` trees) dominates CPU and memory bandwidth:

1. How do Cap'n Proto and FlatBuffers achieve direct in-buffer field reads while supporting forward and backward schema evolution?
2. How does Rust's `rkyv` achieve zero-copy typed access to archived Rust structs, and why is validation (`bytecheck`) mandatory before dereferencing untrusted bytes?
3. Which serialization boundary belongs on the wire/storage ledger versus local ephemeral caches?

## 2. Primary Source Findings

### 2.1 Cap'n Proto Encoding and Traversal Safety (B37)

Cap'n Proto lays out structs in fixed-size 64-bit aligned data and pointer sections so the wire representation is identical to the in-memory representation, requiring zero parsing step on read (see [Cap'n Proto Encoding Specification](https://capnproto.org/encoding.html)).

- **Schema evolution**: New fields are appended at the end of the data or pointer section with zero defaults, enabling forward and backward compatibility without field tags on the wire.
- **Amplification defense**: Because pointers can reference the same target repeatedly (pointer aliasing / billion-laughs bombs), Cap'n Proto readers enforce a strict traversal limit and nesting depth cap on untrusted inputs.

### 2.2 FlatBuffers Vtable Indirection (B38)

FlatBuffers stores a small per-table vtable of field offsets so optional or deprecated fields consume zero bytes in serialized tables when absent (see [FlatBuffers Documentation](https://flatbuffers.dev/)).

- **Cross-language maturity**: FlatBuffers generates idiomatic zero-copy accessors across Rust, TypeScript, C++, Swift, and Kotlin, making it practical for polyglot IPC or shared binary caches when schema evolution is long-lived.

### 2.3 Rust `rkyv` and `bytecheck` Validation (B39)

`rkyv` generates `Archived<T>` mirror types in Rust with relative pointers, allowing `rkyv::access::<Archived<T>, Error>(bytes)` to validate and borrow complex nested structures directly from an aligned byte slice without allocating (see [rkyv Book](https://rkyv.org/), [rkyv Crate Documentation](https://docs.rs/rkyv/latest/rkyv/), and [rkyv/rkyv Repository](https://github.com/rkyv/rkyv)).

- **Validation boundary**: Unchecked zero-copy casts on untrusted network bytes or corrupted disks cause immediate undefined behavior (out-of-bounds relative pointers, invalid enum discriminants, non-UTF-8 strings). Always run `bytecheck` validation on external or disk-loaded bytes, and note that `rkyv` layout tracks Rust type definitions closely, making it ideal for versioned local caches and IPC rather than long-lived cross-version canonical wire formats.

## 3. Comparative Summary

| Format               | Schema Evolution              | Cross-Language Support   | Validation Safety          | Best Fit in ID                              |
| -------------------- | ----------------------------- | ------------------------ | -------------------------- | ------------------------------------------- |
| Cap'n Proto          | Strong (append-only sections) | High (Rust, TS, C++, Go) | Traversal + depth limits   | Canonical RPC envelopes and durable records |
| FlatBuffers          | Strong (vtable offsets)       | Very high (mobile + web) | Built-in verifier          | Polyglot IPC and sparse structured records  |
| `rkyv` + `bytecheck` | Limited (Rust type layout)    | Rust-only                | Mandatory `bytecheck` pass | Versioned local mmap caches and index pages |

## 4. Design Takeaways for ID

1. **Separate durable wire formats from ephemeral local caches**: Use a schema-evolvable, canonical format (such as Cap'n Proto, CBOR, or FlatBuffers) for durable signed journal entries and cross-peer RPCs, reserving `rkyv` for rebuildable version-stamped local index caches.
2. **Enforce strict validation and alignment on every untrusted buffer**: Never call unchecked zero-copy accessors on network or disk payloads; require alignment verification, bounds checking, and traversal-budget caps before reading fields.
3. **Keep signed payloads canonical**: When signing binary structures, hash the exact canonical wire bytes (or a domain-separated digest) so signatures never break across re-encoding or field-default differences.

## 5. References

1. [Cap'n Proto Encoding Specification](https://capnproto.org/encoding.html)
2. [FlatBuffers Documentation](https://flatbuffers.dev/)
3. [rkyv Zero-Copy Deserialization Framework](https://rkyv.org/)
4. [rkyv Crate Documentation](https://docs.rs/rkyv/latest/rkyv/)
5. [rkyv/rkyv GitHub Repository](https://github.com/rkyv/rkyv)
   | Format | Schema Evolution | Cross-Language Support | Validation Safety | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | Cap'n Proto | Strong (append-only sections) | High (Rust, TS, C++, Go) | Traversal + depth limits | Canonical RPC envelopes and durable records |
   | FlatBuffers | Strong (vtable offsets) | Very high (mobile + web) | Built-in verifier | Polyglot IPC and sparse structured records |
   | `rkyv` + `bytecheck` | Limited (Rust type layout) | Rust-only | Mandatory `bytecheck` pass | Versioned local mmap caches and index pages |
