# Research Supplement: MessagePack Binary Serialization (`fixint`, `bin`, `ext`, Timestamp `-1`)

- **Batch**: `21513-b136` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C178`-`C180`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the MessagePack type system, wire format families, shortest-encoding guidance, `str`/`bin` upgrade compatibility, and the standardized timestamp extension type (`-1`) from the [MessagePack Specification (`msgpack/spec.md`)](https://github.com/msgpack/msgpack/blob/master/spec.md) and [msgpack.org](https://msgpack.org/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Type System vs. Format Families & Compactness

- **Two-Layer Model**: MessagePack separates its abstract **type system** (Nil, Boolean, Integer, Float, String, Binary, Array, Map, Extension, Timestamp) from wire **formats** (byte arrays). Serialization maps application objects -> MessagePack type system -> wire formats; deserialization reverses the pipeline.
- **Single-Byte Fixed Encodings**:
  - `positive fixint` (`0XXXXXXX`) encodes a 7-bit unsigned integer (`0`..`127`) in 1 byte; `negative fixint` (`111YYYYY`) encodes a 5-bit negative signed integer (`-32`..`-1`) in 1 byte.
  - `fixstr` (`101XXXXX` + data) encodes strings up to 31 bytes with a 1-byte header; `str 8` (`0xd9`), `str 16`, and `str 32` cover up to `(2^8)-1`, `(2^16)-1`, and `(2^32)-1` bytes.
  - `bin 8` (`0xc4`), `bin 16` (`0xc5`), and `bin 32` encode raw binary byte arrays separately from UTF-8 strings.
- **Shortest-Representation Rule**: When an object can be encoded in multiple formats within a family (e.g., `positive fixint` vs `uint 8`), serializers SHOULD select the format using the smallest number of bytes.
- **Version 4 vs. Version 5 Upgrade Path**: Older v4 implementations lacked the `bin` format family and `str 8` (`0xd9`), using only `raw 16`/`raw 32`. The spec specifies a two-stage migration: first add deserializer support for `bin` and `str 8` in a minor release, then emit distinct `bin`/`str` formats in a major release while offering a compatibility mode that omits `bin` and `str 8`.

### 2.2 Extension Types & Timestamp Extension Type (`-1`)

- **Extension Format Family**: `fixext` and `ext 8` (`0xc7` + 1-byte length + signed 1-byte `type` + data), `ext 16`, and `ext 32` carry typed binary payloads.
- **Timestamp Extension (`type = -1`)**: Represents an instantaneous, timezone-independent point in time up to nanosecond precision across three payload lengths:
  - **Timestamp 32 (4-byte payload)**: 32-bit unsigned seconds since `1970-01-01 00:00:00 UTC` (nanoseconds = `0`), covering `[1970-01-01 00:00:00 UTC, 2106-02-07 06:28:16 UTC)`.
  - **Timestamp 64 (8-byte payload)**: upper 30 bits store nanoseconds (`data64 >> 34`), lower 34 bits store unsigned seconds (`data64 & 0x00000003ffffffff`), covering `[1970-01-01 00:00:00.000000000 UTC, 2514-05-30 01:53:04.000000000 UTC)`.
  - **Timestamp 96 (12-byte payload)**: 32-bit unsigned nanoseconds + 64-bit signed seconds, covering `[-292277022657-01-27 08:29:52 UTC, 292277026596-12-04 15:30:08.000000000 UTC)`.
  - **Nanosecond Bound**: In both Timestamp 64 and Timestamp 96, the nanoseconds component MUST NOT exceed `999999999`.

## 3. Architecture & Operational Guardrails

| Hazard                                         | Root Cause                                                                                               | Guardrail                                                                                                                       |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Wire breakage with legacy MessagePack v4 peers | Emitting `bin 8/16/32` or `str 8` (`0xd9`) before all decoders upgrade                                   | Roll out decoder support for `bin` and `str 8` first, or enable v4 compatibility mode until mixed-version peers retire          |
| Invalid timestamp panic or wrap-around         | Decoding Timestamp 64/96 payloads with `nanoseconds > 999999999` or mis-shifting the 30-bit/34-bit split | Explicitly validate `nsec <= 999_999_999` and verify bit masks (`>> 34` and `& 0x00000003ffffffff`) in unit tests               |
| Non-deterministic byte hashes across encoders  | Assuming every serializer emits minimal-width integers or canonical map key order                        | Never hash raw MessagePack wire bytes for content addressing without enforcing shortest-encoding and deterministic key ordering |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [MessagePack Specification (`msgpack/spec.md`) -- GitHub](https://github.com/msgpack/msgpack/blob/master/spec.md)
- [MessagePack Overview & Implementations -- msgpack.org](https://msgpack.org/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Wire breakage with legacy MessagePack v4 peers | Emitting `bin 8/16/32` or `str 8` (`0xd9`) before all decoders upgrade | Roll out decoder support for `bin` and `str 8` first, or enable v4 compatibility mode until mixed-version peers retire |
  | Invalid timestamp panic or wrap-around | Decoding Timestamp 64/96 payloads with `nanoseconds > 999999999` or mis-shifting the 30-bit/34-bit split | Explicitly validate `nsec <= 999_999_999` and verify bit masks (`>> 34` and `& 0x00000003ffffffff`) in unit tests |
  | Non-deterministic byte hashes across encoders | Assuming every serializer emits minimal-width integers or canonical map key order | Never hash raw MessagePack wire bytes for content addressing without enforcing shortest-encoding and deterministic key ordering |
