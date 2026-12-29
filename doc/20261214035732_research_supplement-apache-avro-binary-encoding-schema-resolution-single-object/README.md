# Research Supplement: Apache Avro -- Binary Encoding, Schema Resolution & Single-Object Encoding

- **Batch**: `21513-b140` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C184`-`C186`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Apache Avro's tagless binary encoding, writer-vs-reader schema resolution requirements, union default semantics, and the Single-Object Encoding wire header from the official [Apache Avro Specification](https://avro.apache.org/docs/1.11.1/specification/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Tagless Binary Encoding & Primitive Representations

- **No Field Tags or Separators**: Avro's binary encoding omits field names, per-field type tags, and record/field separators, traversing the schema strictly depth-first, left-to-right. Consequently, a reader **cannot** decode raw binary Avro bytes without the exact **writer schema** (or one with identical Parsing Canonical Form) used during serialization.
- **Primitive Wire Layouts**:
  - `null`: written as **zero bytes**.
  - `boolean`: written as a **single byte** (`0` for `false`, `1` for `true`).
  - `int` and `long`: written using **variable-length ZigZag encoding** so small-magnitude negative and positive integers encode compactly.
- **Union Default Rule**: Default values declared on a union field **must correspond to the first schema in the union** (e.g., `["null", "string"]` with `"default": null`).

### 2.2 Schema Resolution & Single-Object Encoding (`C3 01`)

- **Dual-Schema Evolution**: To read historical data into a newer application schema, the reader supplies both the **writer's schema** and the **reader's schema** to Avro Schema Resolution, which maps matching fields by name, fills missing reader fields from defaults, skips removed writer fields, and promotes compatible numeric types (e.g., `int` to `long`).
- **Single-Object Encoding Specification**: When individual Avro records are sent over message queues or RPCs where embedding the full JSON schema per message is too large, Avro defines a compact 10-byte framing prefix:
  1. **2-byte magic marker**: `0xC3 0x01` (identifies Avro Single-Object Encoding version 1 and lets consumers quickly reject non-Avro payloads before fingerprint lookup).
  2. **8-byte little-endian `CRC-64-AVRO` fingerprint** of the writer schema's Parsing Canonical Form.
  3. **Binary-encoded Avro object payload**.

## 3. Architecture & Operational Guardrails

| Hazard                                                | Root Cause                                                                                                        | Guardrail                                                                                                                                                        |
| ----------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Silent data corruption or EOF errors on schema change | Decoding raw Avro binary payloads with only the new reader schema instead of supplying the original writer schema | Always frame standalone messages with Single-Object Encoding (`C3 01` + `CRC-64-AVRO` fingerprint) or an Object Container File header carrying the writer schema |
| Schema validation failure on optional fields          | Declaring `["string", "null"]` with `"default": null` when Avro requires union defaults to match the first branch | Place `"null"` first in nullable unions (`["null", "T"]`) whenever `"default": null` is required                                                                 |
| Broken schema fingerprint lookup across languages     | Computing fingerprints on raw pretty-printed JSON instead of Avro Parsing Canonical Form                          | Normalize schemas to Parsing Canonical Form before computing the 8-byte little-endian `CRC-64-AVRO` fingerprint                                                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Apache Avro 1.11.1 Specification -- Apache Software Foundation](https://avro.apache.org/docs/1.11.1/specification/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Schema validation failure on optional fields | Declaring `["string", "null"]` with `"default": null` when Avro requires union defaults to match the first branch | Place `"null"` first in nullable unions (`["null", "T"]`) whenever `"default": null` is required |
  | Broken schema fingerprint lookup across languages | Computing fingerprints on raw pretty-printed JSON instead of Avro Parsing Canonical Form | Normalize schemas to Parsing Canonical Form before computing the 8-byte little-endian `CRC-64-AVRO` fingerprint |
