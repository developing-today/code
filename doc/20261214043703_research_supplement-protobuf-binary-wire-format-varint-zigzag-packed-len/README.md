# Research Supplement: Protocol Buffers Binary Wire Format (`VARINT`, `I64`, `LEN`, `I32`, ZigZag & Packed Fields)

- **Batch**: `21513-b142` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C187`-`C189`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Protocol Buffers binary wire grammar -- tag bit layout, core wire types (`VARINT`, `I64`, `LEN`, `I32`), ZigZag signed integer mapping, length-prefixed payload caps, and packed repeated scalar encoding -- from the official [Protocol Buffers Encoding Guide](https://protobuf.dev/programming-guides/encoding/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Message Grammar & Core Wire Types

- **Tag-Value Stream (`(tag value)*`)**: A serialized protobuf message is a sequence of zero or more `(tag, value)` pairs where `tag = (field_number << 3) | wire_type`. The least significant 3 bits carry the `wire_type`, allowing parsers to skip unknown fields cleanly without knowing their `.proto` schema.
- **Core Wire Types**:
  - `VARINT`: Encodes `int32`, `int64`, `uint32`, `uint64`, `bool`, `enum`, `sint32`, and `sint64`.
  - `I64`: Encodes `sfixed64`, `fixed64`, and `double` as 8-byte little-endian values (IEEE 754 double-precision for `double`).
  - `LEN` (length-prefixed): Encodes an `int32` varint byte length followed by a submessage, UTF-8 `string`, `bytes`, or `packed` repeated scalar sequence. Both `string` and `bytes` are capped at **2 GiB** (`2GB` max) and `string` values must be valid UTF-8.
  - `I32`: Encodes `sfixed32`, `fixed32`, and `float` as 4-byte little-endian values.

### 2.2 ZigZag Encoding & Packed Repeated Scalars

- **ZigZag (`sint32` / `sint64`)**: Standard `int32`/`int64` negative values encode as 10-byte two's-complement varints. ZigZag remaps signed integers to unsigned integers (`0 -> 0`, `-1 -> 1`, `+1 -> 2`, `-2 -> 3`, ...) via `(n << 1) ^ (n >> (bits - 1))` so small negative values encode in 1 byte.
- **Packed Repeated Scalars**: Under `LEN`, packed repeated numeric/varint/fixed fields (`varint* | i32* | i64*`) omit per-element tags after the single outer field tag + byte length, cutting per-element framing overhead from 1+ bytes per item to 1 tag per field.

## 3. Architecture & Operational Guardrails

| Hazard                                                    | Root Cause                                                                                                         | Guardrail                                                                                                                                                      |
| --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Bloated wire payloads for frequently negative integers    | Using `int32`/`int64` instead of `sint32`/`sint64` for signed deltas or coordinates                                | Use `sint32`/`sint64` (ZigZag) for signed fields that frequently hold negative values, and `fixed32`/`fixed64` when values are uniformly random (e.g., hashes) |
| Deserialization failures on binary blobs or huge payloads | Storing arbitrary non-UTF-8 bytes in `string` fields or exceeding the 2 GiB single-message limit                   | Use `bytes` for non-UTF-8 binary data and stream or chunk payloads well below the 2 GiB protobuf ceiling                                                       |
| Wire-incompatible schema evolution                        | Changing a field's number or switching between incompatible wire types (e.g., `int32` `VARINT` to `fixed32` `I32`) | Never reuse retired field numbers (mark them `reserved`) and verify wire-type compatibility before altering existing field types                               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Encoding -- Protocol Buffers Documentation](https://protobuf.dev/programming-guides/encoding/)
