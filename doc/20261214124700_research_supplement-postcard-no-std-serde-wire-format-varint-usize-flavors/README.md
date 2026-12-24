# Research Supplement: Postcard -- `#![no_std]` Serde Wire Format, Varints & Flavors

- **Batch**: `21513-b158` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C208`-`C210`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Postcard Wire Format Specification](https://postcard.jamesmunns.com/wire-format) and the [`postcard` crate documentation](https://docs.rs/postcard), covering its stable v1.0+ `#![no_std]` Serde binary encoding, varint and platform-`usize` length rules, strict primitive validation, and composable `Flavors` middleware.

## 2. Compact Varint & Primitive Encoding Rules (`C208`)

Postcard is a non-self-describing, schema-driven binary format optimized for embedded `#![no_std]` Rust targets (prioritizing memory usage, code size, developer time, and CPU time):

- **Varints for integers > 8 bits**: `i8` (two's complement) and `u8` occupy 1 raw byte; all larger signed and unsigned integers (`i16..i128`, `u16..u128`), enum discriminants (`varint(u32)`), and variable-length prefixes (`varint(usize)`) use varint encoding.
- **Fixed-width little-endian floats**: `f32` (4 bytes) and `f64` (8 bytes) are bitwise-converted to `u32`/`u64` and written in little-endian byte order -- never varint-encoded.
- **Zero-byte and minimal wrappers**: `unit` (`()`) and `unit_struct` occupy **0 bytes** on the wire; `newtype_struct` encodes identically to its inner type; fixed-size `tuple` / `tuple_struct` omit length prefixes; `Option` uses `0x00` (`None`) or `0x01` followed by the value (`Some`).

## 3. Strict Decoding Validation & Cross-Architecture `usize` Hazard (`C209`)

- **Strict `bool` and `char` checks**: `bool` accepts only `0x00` (`false`) or `0x01` (`true`); any other byte is a decode error. `char` is encoded as a UTF-8 string and decoders MUST reject empty strings, invalid UTF-8, or strings containing more than one Unicode scalar value.
- **Platform-width `varint(usize)` lengths**: Strings, byte arrays, and sequences encode their lengths as `varint(usize)` (`varint(u32)` on 32-bit targets, `varint(u64)` on 64-bit targets). A length emitted by a 64-bit host that exceeds `u32::MAX` fails to decode on a 32-bit microcontroller.

## 4. Composable `Flavors` and `#![no_std]` Cargo Feature Hygiene (`C210`)

- **`Flavors` middleware**: Postcard provides pluggable `ser_flavors` / `de_flavors` pipelines (e.g., slice buffers, `heapless::Vec`, COBS framing, CRC suffixes) without duplicating schema code between microcontrollers and servers.
- **Library crate feature hygiene**: Because Cargo unifies features across the dependency graph, library crates MUST set `default-features = false` on both `postcard` and `serde`, and prefer `heapless-v0_9` over the legacy default `heapless` (v0.7) feature.

## 5. Actionable Engineering & Lint Takeaways

1. **Always set `default-features = false` on `postcard` and `serde` in library crates**: Prevent accidental `std` unification from breaking `#![no_std]` embedded consumers.
2. **Bound sequence/string lengths explicitly for 32-bit/64-bit interoperability**: Remember `varint(usize)` fails cleanly if a 64-bit sender exceeds a 32-bit target's `usize`.
3. **Never change struct field order or enum variant order without explicit versioning**: Postcard is non-self-describing and encodes structs/tuples positionally with `varint(u32)` discriminants.

## 6. References

- [The Postcard Wire Format Specification](https://postcard.jamesmunns.com/wire-format)
- [Docs.rs: `postcard` Crate Documentation](https://docs.rs/postcard)
- [Crates.io: `postcard` Package](https://crates.io/crates/postcard)
