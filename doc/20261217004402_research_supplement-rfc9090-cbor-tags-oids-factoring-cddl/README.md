# Research Supplement: RFC 9090 -- CBOR Tags for Object Identifiers (OIDs)

- **Batch**: `21513-b275`
- **Track / Cells**: Track C (`C364`-`C366`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Overview and Registered CBOR Tags

RFC 9090 (July 2021, Proposed Standard; C. Bormann, IETF CBOR Working Group) defines compact CBOR tags for ASN.1 Object Identifiers (OIDs) using the BER content bytes (X.690 Clauses 8.19 and 8.20) inside CBOR byte strings (`bstr`, major type 2). Definite-length encoding is recommended for tagged byte strings to simplify byte-wise matching and search.

| CBOR Tag            | CDDL Recommended Type Name | Semantics                                                             | Wire Example                                                                |
| ------------------- | -------------------------- | --------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| `111` (`0xD8 0x6F`) | `oid = #6.111(bstr)`       | Absolute ASN.1 Object Identifier (BER contents per X.690 Clause 8.19) | SHA-256 (`2.16.840.1.101.3.4.2.1`) -> `D8 6F 49 60 86 48 01 65 03 04 02 01` |
| `110` (`0xD8 0x6E`) | `roid = #6.110(bstr)`      | Relative ASN.1 Object Identifier (BER contents per X.690 Clause 8.20) | `.1.1.29` -> `D8 6E 43 01 01 1D`                                            |
| `112` (`0xD8 0x70`) | `pen = #6.112(bstr)`       | Compact encoding for Private Enterprise Number (PEN) sub-arc OIDs     | Shorter preferred serialization inside tag `111` contexts                   |

## 2. Tag Factoring Across Arrays and Maps

RFC 9090 allows tags `111` and `110` to wrap **arrays** and **maps** in addition to single byte strings:

- **Array Factoring**: Applying tag `111` (or `110`) to an array (including nested multi-dimensional arrays) implicitly tags all enclosed byte strings as OIDs (or relative OIDs) without repeating the two-byte tag header on every element.
- **Map Key Factoring**: Applying the tag to a CBOR map implicitly tags all **keys** of the map as OIDs.
- **Preferred Serialization**: Inside a tag-factored `111` container, individual PEN OIDs may still use tag `112` when that yields a shorter representation (RFC 9090 Section 4.1).

## 3. CDDL Control Operators

RFC 9090 introduces three CDDL (RFC 8610) control operators targeting byte strings (`bstr`):

- **`.sdnv`**: Matches a `bstr` containing a single BER Self-Delimiting Numeric Value (RFC 6256) corresponding to an unsigned integer control type.
- **`.sdnvseq`**: Matches a `bstr` containing a sequence of BER SDNVs decoding to an array of unsigned integers matching the control type (as used in tag `110` relative OIDs).
- **`.oid`**: Matches a `bstr` encoded like `.sdnvseq` with the ASN.1 `X * 40 + Y` first-subidentifier translation applied for absolute OIDs.

## 4. Engineering Relevance

- Protocols bridging X.509/ASN.1 ecosystems (PKIX extensions, cryptographic algorithm identifiers, SNMP/MIB telemetry, or CoAP/CBOR attestation claims) with CBOR payloads avoid stringified dotted-decimal overhead by using tags `111`/`110`/`112`.
- Decoders validating RFC 9090 inputs should enforce definite-length `bstr` encoding where deterministic CBOR is required and reject malformed BER subidentifier sequences (for example, leading `0x80` non-minimal SDNV padding or truncated continuation octets).

## 5. Primary Sources

- [RFC 9090: Concise Binary Object Representation (CBOR) Tags for Object Identifiers](https://www.rfc-editor.org/info/rfc9090/)
- [IETF Datatracker: draft-ietf-cbor-tags-oid-04](https://datatracker.ietf.org/doc/draft-ietf-cbor-tags-oid/04/)
