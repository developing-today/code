# Research Supplement: Bebop Binary Wire Format -- Structs, Messages & Unions

- **Batch**: `21513-b169` (`code-producer-seat`)
- **Track / Cells**: Track C (`C223`-`C225`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [Bebop Wire Format Reference](https://docs.bebop.sh/reference/wire-format/) and [Bebop Union Reference](https://docs.bebop.sh/reference/union/), detailing Bebop's little-endian primitive encodings, UTC date representation, and the wire framing and schema-evolution trade-offs across `struct`, `message`, and `union` records.

## 2. Little-Endian Primitives & UTC Date Encoding (`C223`)

- **Uniform little-endian encoding**: Every multi-byte primitive on the Bebop wire is little-endian: fixed-width signed/unsigned integers, 4-byte (`float32`) and 8-byte (`float64`) IEEE 754 floats, 1-byte booleans (`0x00` false, `0x01` true), and enums encoded as their underlying integer type (defaulting to `uint32`).
- **Date wire representation**: Dates are encoded as a `uint64` count of 100-nanosecond ticks since `00:00:00 UTC on January 1, 1 A.D.`, with the top 2 bits ignored by decoders; all dates on the wire are strictly UTC.

## 3. `struct` vs `message` Framing & Evolution (`C224`)

- **`struct` (compact, schema-immutable)**: Encodes fields contiguously in declaration order with no per-field length prefix, no field-index tags, and no terminator byte. This yields minimal wire overhead and fast sequential reads, but adding, removing, or reordering fields breaks wire compatibility.
- **`message` (evolvable, optional fields)**: Framed by a `uint32` body length prefix, followed by a sequence of `(1-byte field index, encoded field value)` pairs, terminated by a `0x00` sentinel byte. Fields may be omitted when absent, and unknown fields can be skipped cleanly using the enclosing `uint32` body length when evolving schemas.

## 4. `union` Framing & Forward-Compatible Skipping (`C225`)

- **Tagged length-prefixed framing**: A Bebop `union` is encoded as a `uint32` length prefix, followed by a 1-byte discriminator (branch tag), followed by the inline `struct` or `message` payload for that branch.
- **Forward compatibility**: Because the `uint32` length precedes the 1-byte discriminator, an older decoder encountering an unrecognized discriminator tag can skip the entire union payload safely without knowing the new branch's layout.

## 5. Actionable Engineering Takeaways

1. **Use `struct` only for fixed mathematical or geometry primitives**: Reserve `struct` for leaf types whose fields will never change (e.g., coordinates, UUIDs, fixed headers); default to `message` for application records that will evolve.
2. **Rely on `union` length prefixes for rolling upgrades**: Adding new branches to a `union` remains forward-compatible for older consumers provided they handle an unknown-branch fallback cleanly.
3. **Validate `uint32` length prefixes against remaining buffer bounds before skipping**: Prevents out-of-bounds reads when decoding untrusted `message` or `union` frames.

## 6. References

- [Bebop Reference: Wire Format](https://docs.bebop.sh/reference/wire-format/)
- [Bebop Reference: Unions](https://docs.bebop.sh/reference/union/)
