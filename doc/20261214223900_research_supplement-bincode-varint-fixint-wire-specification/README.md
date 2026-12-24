# Research Supplement: Rust `bincode` -- Varint vs Fixint Wire Specification & Validation

- **Batch**: `21513-b178` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C235`-`C237`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [`bincode-next` Wire Format Specification](https://docs.rs/bincode-next/latest/bincode_next/spec/index.html), the [Bincode Project Reference](https://apich.org/projects/bincode/), and [Bincode Library Documentation](https://context7.com/bincode-org/bincode), detailing `Configuration` parameters, `VarintEncoding` vs `FixintEncoding` wire layouts, strict primitive validation, and modern extensions.

## 2. Explicit `Configuration` & `VarintEncoding` vs `FixintEncoding` (`C235`)

- **Call-site wire configuration**: Because `bincode` omits self-describing field tags and schema headers, producer and consumer must agree on the exact `Configuration`:
  - **Endianness**: `with_little_endian()` (default) vs `with_big_endian()`.
  - **Integer encoding**: `standard()` in 2.x/3.x uses `VarintEncoding` (little-endian, no byte limit), whereas `config::legacy()` uses `Configuration<LittleEndian, Fixint, NoLimit>` for 1.x wire compatibility.
  - **Byte limits**: Always configure an explicit upper bound when decoding untrusted input so crafted length prefixes cannot trigger unbounded allocations.
- **`VarintEncoding` unsigned marker layout**:
  - `0..=250`: 1 byte directly.
  - `251..=2^16-1`: marker byte `251` followed by `u16`.
  - `2^16..=2^32-1`: marker byte `252` followed by `u32`.
  - `2^32..=2^64-1`: marker byte `253` followed by `u64`.
  - `2^64..=2^128-1`: marker byte `254` followed by `u128`.
- **`FixintEncoding` layout**: Fixed-width integers in the configured endianness, enum discriminants as `u32`, and lengths/`usize` encoded as `u64`.

## 3. Strict Primitive Validation & Framing (`C236`)

- **Strict `bool` and `char` checks**: `bool` must decode from `0` or `1` (any other byte returns `InvalidBooleanValue`); `char` must be a valid 32-bit Unicode Scalar Value (`0x0000..=0xD7FF` or `0xE000..=0x10FFFF`, else `InvalidCharEncoding`).
- **Floating-point and string rules**: IEEE 754 `f32`/`f64` values preserve subnormals and NaN bit patterns in the configured endianness; strings and collections are length-prefixed using the configured `IntEncoding` with UTF-8 payloads (no BOM or null terminator).

## 4. Schema Evolution Limits & Modern `bincode-next` Extensions (`C237`)

- **Not self-describing**: Reordering struct fields, changing integer widths under `FixintEncoding`, or switching between `standard()` and `legacy()` silently breaks wire compatibility unless wrapped in an explicit version envelope.
- **Modern `bincode-next` additions**: Adds a `no_std` core, SIMD-accelerated varint scanning (SSE2/NEON), bit-packed field support, and opt-in 64-bit schema+configuration fingerprinting to catch producer/consumer mismatches early.

## 5. Actionable Engineering Takeaways

1. **Always set a byte limit when decoding untrusted `bincode` payloads**: Prevents malicious length prefixes from exhausting memory.
2. **Pin `standard()` vs `legacy()` explicitly in shared protocol constants**: Avoids accidental 1.x/2.x wire-format drift across services.
3. **Version-tag persisted or RPC payloads externally (or use schema+config fingerprinting)**: Compensates for `bincode`'s intentionally non-self-describing wire format.

## 6. References

- [docs.rs: `bincode_next::spec` -- Bincode Wire Specification](https://docs.rs/bincode-next/latest/bincode_next/spec/index.html)
- [Apich: Bincode Project Overview](https://apich.org/projects/bincode/)
- [Context7: `bincode-org/bincode` Documentation](https://context7.com/bincode-org/bincode)
