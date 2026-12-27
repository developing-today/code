# RFC 9992: Routing in Fat Trees (RIFT) Key/Value Topology Information Elements Structure and Processing

- **Document:** [RFC 9992](https://www.rfc-editor.org/info/rfc9992/)
- **DOI:** `10.17487/RFC9992`
- **Status:** Proposed Standard (IETF Standards Track)
- **Date:** June 2026
- **Working Group / Area:** RIFT / Routing (RTG)
- **Authors:** J. Head, Ed. (HPE), T. Przygienda (HPE)
- **Relationships:** Builds on RFC 9692 (RIFT: Routing in Fat Trees)

## 1. Purpose and Scope

RFC 9992 defines the wire structure, sub-typing rules, southbound tie-breaking semantics, and targeted southbound flooding mechanism for Key/Value Topology Information Elements (KV TIEs) in Routing in Fat Trees (RIFT, RFC 9692). KV TIEs allow RIFT fabrics to carry extensible metadata (such as operational telemetry, controller hints, or fabric-scoped key/value bindings) without altering core routing TIE schemas.

## 2. Key/Value Structure and Validation

RFC 9992 RECOMMENDS encoding KV payloads via a serialized Apache Thrift model. Two header layouts are defined (Section 2):

### 2.1 Generic KV Header

| Field            | Width    | Valid Range     | Validation Rule                                                                   |
| ---------------- | -------- | --------------- | --------------------------------------------------------------------------------- |
| `Key Type`       | 1 byte   | `1..255`        | Value `0` is illegal; receiver MUST discard the KV element and log at least once. |
| `Key Identifier` | 3 bytes  | `1..16777215`   | Value `0` is illegal; receiver MUST discard the KV element and log at least once. |
| `Values`         | Variable | Opaque / Thrift | Interpreted according to `Key Type` and `Key Identifier`.                         |

### 2.2 Sub-Type KV Header

The Sub-Type header MUST be used for Experimental (`Key Type = 1`) and Well-Known (`Key Type = 2`) keys, and is OPTIONAL for other key types:

| Field                | Width    | Valid Range     | Validation Rule                                                                |
| -------------------- | -------- | --------------- | ------------------------------------------------------------------------------ |
| `Key Type`           | 1 byte   | `1..255`        | `0` is illegal (discard and log).                                              |
| `Key Sub-Type`       | 1 byte   | `1..255`        | `0` is illegal (discard and log).                                              |
| `Key Sub-Identifier` | 2 bytes  | `1..65535`      | `0` is illegal (discard and log).                                              |
| `Values`             | Variable | Opaque / Thrift | Interpreted according to `Key Type`, `Key Sub-Type`, and `Key Sub-Identifier`. |

### 2.3 Defined Key Types

- **`Key Type = 1` (Experimental):** MUST use the Sub-Type header.
- **`Key Type = 2` (Well-Known):** MUST use the Sub-Type header; sub-types are governed by the IANA `RIFT Well-Known Key Sub-Types` registry.
- **`Key Type = 3` (OUI):** Uses the Generic header where the 3-byte `Key Identifier` carries an IEEE 24-bit Organizationally Unique Identifier (OUI) and `Values` carries vendor-specific data.

## 3. Southbound Tie-Breaking and Well-Known Sub-Type 127

When a RIFT node receives identical keys from multiple northbound neighbors, it resolves the conflict by selecting the entry associated with the highest System ID (RFC 9692 Section 6.8.5.1).

To ensure deterministic tie-breaking across all implementations, Section 3.1 reserves Well-Known Key Sub-Type `127` (**Southbound Tie-Break Sub-Type**), which MUST be supported by every RFC 9992 implementation. Its normative Thrift schema is:

```thrift
const byte GlobalSystemIdentifierKV = 127

struct SystemIdentifierKV {
    1: required common.SystemIDType system_id;
    2: optional common.LevelType level;
}
```

All signed Thrift integer fields used in RIFT KV schemas MUST be treated as unsigned values when comparing identifiers or encoding bitfields.

## 4. Key Target and Targeted Southbound Flooding

Section 3.2 defines an optional 64-bit `Key Target` field (`0..2^64-1`) that scopes southbound KV TIE flooding to a subset of fabric nodes:

1. **Directionality:** `Key Target` applies strictly to southbound KV TIEs. It MUST NOT appear in northbound KV TIEs; if a node receives a northbound KV TIE containing a `Key Target`, it MUST ignore the `Key Target` and log an error.
2. **Re-origination:** Nodes re-originating southbound KV TIEs MUST preserve the `Key Target` value.
3. **Reserved Target Values:**
   - `0` (`0x0000000000000000`): Targets all nodes in the southbound scope.
   - `2^64 - 1` (`0xFFFFFFFFFFFFFFFF`, all 1s): Targets all leaf nodes.
4. **Bloom-Filter Target Derivation:** Any other 64-bit value is a Bloom filter built from one or more target identifiers using three normative 64-bit seeds:
   - `RANDOMSEEDS = [67438371571u64, 37087353685u64, 88675895388u64]`
   - For each seed `s` in `RANDOMSEEDS`, start with `v` rotated left by `s`, fold each native-endian byte of the target identifier via `v = v.rotate_right(4) ^ byte`, compute `bit = v % 64`, and OR `(1u64 << bit)` into the 64-bit target mask.
5. **Group Membership Removal:** When a node is removed from a target group, the originator SHOULD flood a newer KV TIE with a very short lifetime targeting the removed node(s) so stale Link State Database (LSDB) entries are purged promptly.

## 5. IANA Considerations

- Creates the **RIFT Well-Known Key Sub-Types** registry under the RIFT parameters group with registration policy **Expert Review**:
  - `0`: Illegal
  - `127`: Southbound Tie-Break Sub-Type (RFC 9992)
- Updates `RIFTCommonKVTypes` to align with RFC 9992 key types and sub-type rules.

## 6. Security Considerations

RFC 9992 introduces no new security threats beyond those already analyzed in RFC 9692. Implementers MUST enforce the illegal-zero discard rules and northbound `Key Target` checks to prevent malformed KV elements from polluting LSDB state or triggering unbounded log flooding (implementations MUST rate-limit or log-once on repeated malformed KV elements).
