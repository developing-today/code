# Research Supplement: RFC 8949 -- `CBOR` Major Types, Tags & Core Deterministic Encoding

- **Batch**: `21513-b127` (`code-producer-seat`)
- **Track / Cells**: Track C (`C166`-`C168`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Concise Binary Object Representation (`CBOR`) major types, indefinite-length rules, and Core Deterministic Encoding Requirements from [RFC 8949: Concise Binary Object Representation (CBOR)](https://www.rfc-editor.org/info/rfc8949/) and [RFC 8949 Inline Errata](https://www.rfc-editor.org/rfc/inline-errata/rfc8949.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Major Types & Compact Integer Map Keys

- **Compact Binary Model**: CBOR targets extremely small code size, compact wire messages, and schema-less extensibility without version negotiation. Its data model covers unsigned/negative integers (major types 0 and 1), byte strings (2), UTF-8 text strings (3), arrays (4), maps (5), tagged data items (6), and floating-point/simple values (7).
- **Indefinite-Length Boundaries (Additional Information = 31)**: Major types 2 through 5 may use indefinite-length encoding terminated by a `break` stop code (`0xff`), where indefinite byte/text strings enclose only definite-length chunks of the same type; major types 0 and 1 with additional info 31 are **not well-formed**.
- **Constrained-Device Key Efficiency**: Protocols on constrained devices frequently use small integers as map keys because values `0..23` (and `-1..-24`) fit in a single byte together with the major type.

### 2.2 Core Deterministic Encoding Requirements (Section 4.2.1)

- **Preferred Serialization**: Whenever cryptographic hashing, signing (e.g., COSE/EDHOC), or canonical comparison requires deterministic bytes, RFC 8949 Section 4.2.1 requires **preferred serialization**: integer arguments, lengths in major types 2 through 5, and tag numbers MUST be encoded in the shortest possible form (for example, `0..23` in the initial byte, never padded to a 16-bit integer).
- **Deterministic Ordering & Side Channels**: Deterministic encoding also forbids indefinite-length items and requires canonical sorting of map keys (eliminating map-order ambiguity and reducing timing/cache side-channel variance across encoders).

## 3. Architecture & Operational Guardrails

| Hazard                                                           | Root Cause                                                                                    | Guardrail                                                                                                        |
| ---------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Signature verification failures across CBOR implementations      | One peer emitting non-shortest integer lengths or unsorted map keys in signed payloads        | Enforce RFC 8949 Section 4.2.1 Core Deterministic Encoding on all hashed/signed CBOR envelopes                   |
| Parser resource exhaustion from nested indefinite-length streams | Accepting unbounded indefinite-length arrays/maps on untrusted network inputs                 | Cap nesting depth, total item counts, and forbid indefinite-length encoding where deterministic CBOR is expected |
| Interoperability loss during CBOR-to-JSON conversion             | Using non-string map keys or binary/non-finite IEEE 754 values without a defined JSON mapping | Restrict JSON-bridged CBOR schemas to I-JSON (`RFC 7493`) compatible types and explicit base64url tags           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8949: Concise Binary Object Representation (CBOR) -- RFC Editor](https://www.rfc-editor.org/info/rfc8949/)
- [RFC 8949 Inline Errata -- RFC Editor](https://www.rfc-editor.org/rfc/inline-errata/rfc8949.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Signature verification failures across CBOR implementations | One peer emitting non-shortest integer lengths or unsorted map keys in signed payloads | Enforce RFC 8949 Section 4.2.1 Core Deterministic Encoding on all hashed/signed CBOR envelopes |
  | Parser resource exhaustion from nested indefinite-length streams | Accepting unbounded indefinite-length arrays/maps on untrusted network inputs | Cap nesting depth, total item counts, and forbid indefinite-length encoding where deterministic CBOR is expected |
  | Interoperability loss during CBOR-to-JSON conversion | Using non-string map keys or binary/non-finite IEEE 754 values without a defined JSON mapping | Restrict JSON-bridged CBOR schemas to I-JSON (`RFC 7493`) compatible types and explicit base64url tags |
