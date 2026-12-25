# Research Supplement: BSON v1.1 -- Binary JSON Wire Format, Type Tags & `ObjectId` Layout

- **Batch**: `21513-b145` (`code-producer-seat`)
- **Track / Cells**: Track C (`C190`-`C192`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Binary JSON (BSON) v1.1 wire grammar, length-prefixed traversability, array encoding, and non-JSON native types (`ObjectId`, `Date`, `Timestamp`, `Decimal128`, `BinData`) from the official [BSON Specification v1.1](https://bsonspec.org/spec.html) and [MongoDB BSON Types Reference](https://www.mongodb.com/docs/manual/reference/bson-types/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Little-Endian Length-Prefixed Framing

- **Byte Order**: All numeric terminals (`int32`, `int64`, `uint64`, `double`) are serialized in **little-endian** byte order.
- **Document Grammar**: `document ::= int32 e_list unsigned_byte(0)`, where the leading `int32` is the total byte length of the document (including the 4-byte length prefix and the trailing `0x00` terminator). This length prefix lets readers skip entire subdocuments in O(1) time without scanning field by field.
- **Strings & Arrays**:
  - BSON strings encode as `int32 (byte*) unsigned_byte(0)`, where `int32` counts the UTF-8 payload bytes **plus one** for the trailing NUL byte.
  - BSON arrays are encoded as standard BSON documents whose keys are sequential decimal ASCII integers starting at `"0"` (e.g., `["red", "blue"]` encodes as `{"0": "red", "1": "blue"}`).

### 2.2 Non-JSON Native Types & `BinData` Subtypes

- **`ObjectId` (12 bytes)**: Composed of a 4-byte timestamp (seconds since Unix epoch), a 5-byte random value generated once per client process, and a 3-byte per-process incrementing counter initialized randomly.
- **`Date` vs. `Timestamp`**:
  - BSON `Date` (UTC datetime) is a signed 64-bit integer counting **milliseconds** since the Unix epoch (negative values represent pre-1970 dates).
  - BSON `Timestamp` (type byte `17`) is a 64-bit internal MongoDB replication/oplog value combining a 32-bit epoch-seconds component and a 32-bit per-second incrementing ordinal -- distinct from application `Date` values.
- **`Decimal128` & `BinData`**: `Decimal128` provides 128-bit IEEE decimal precision for financial values. `BinData` encodes as `int32 subtype (byte*)` where `subtype` identifies payload semantics (e.g., subtype `9` for densely packed numeric `Vector` arrays of 1-bit packed binary, `int8`, or `float32`).

## 3. Architecture & Operational Guardrails

| Hazard                                             | Root Cause                                                                                                       | Guardrail                                                                                                            |
| -------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Silent precision loss or date/oplog mismatch       | Confusing BSON `Timestamp` (internal 32-bit sec + 32-bit ordinal) with BSON `Date` (64-bit epoch ms)             | Use BSON `Date` for application timestamps and reserve BSON `Timestamp` strictly for replication/oplog metadata      |
| Wire-size inflation on large scalar arrays         | BSON encodes arrays as documents with ASCII string keys (`"0"`, `"1"`, ...) and repeats field names per document | Pack homogeneous numeric arrays into `BinData` (e.g., subtype `9` Vector) or use columnar formats for bulk analytics |
| Off-by-one string framing errors in custom parsers | Forgetting that a BSON `string`'s leading `int32` length includes the trailing `0x00` byte                       | Validate `len >= 1` and trailing byte `== 0x00`, slicing `payload[..len - 1]` for UTF-8 decoding                     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [BSON (Binary JSON) Specification Version 1.1 -- bsonspec.org](https://bsonspec.org/spec.html)
- [MongoDB BSON Types -- MongoDB Database Manual](https://www.mongodb.com/docs/manual/reference/bson-types/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent precision loss or date/oplog mismatch | Confusing BSON `Timestamp` (internal 32-bit sec + 32-bit ordinal) with BSON `Date` (64-bit epoch ms) | Use BSON `Date` for application timestamps and reserve BSON `Timestamp` strictly for replication/oplog metadata |
  | Wire-size inflation on large scalar arrays | BSON encodes arrays as documents with ASCII string keys (`"0"`, `"1"`, ...) and repeats field names per document | Pack homogeneous numeric arrays into `BinData` (e.g., subtype `9` Vector) or use columnar formats for bulk analytics |
  | Off-by-one string framing errors in custom parsers | Forgetting that a BSON `string`'s leading `int32` length includes the trailing `0x00` byte | Validate `len >= 1` and trailing byte `== 0x00`, slicing `payload[..len - 1]` for UTF-8 decoding |
