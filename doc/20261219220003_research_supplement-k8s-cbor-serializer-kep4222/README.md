# Research Supplement: Kubernetes KEP-4222 -- CBOR Serializer (F547-F549)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track F (`F547-F549`)
- **Primary Sources**:
  - [KEP-4222: CBOR Serializer - Kubernetes Contributors](https://www.kubernetes.dev/resources/keps/4222/)
  - [kubernetes/enhancements#4222](https://github.com/kubernetes/enhancements/issues/4222)

## Overview

KEP-4222 (SIG API Machinery) introduces CBOR (Concise Binary Object Representation, RFC 8949 / IETF STD 94) as an alternative to JSON for serializing Kubernetes resources in client request/response bodies and for superseding JSON in `apiextensions-apiserver` storage serialization of Custom Resources. Explicitly out of scope (non-goals) are replacing existing Protobuf usage, achieving dramatic payload compression beyond a modest size reduction, or replacing all YAML/JSON workflows.

## Key Design Invariants

1. **String Encoding and UTF-8 Validity**:
   - CBOR distinguishes text strings from byte strings, and CBOR text strings containing invalid UTF-8 are well-formed yet invalid CBOR (with no JSON-style escape sequences).
   - Following Protobuf precedent, the serializer encodes Go strings using CBOR byte strings unless the encoder can guarantee valid UTF-8, ensuring the server never emits a byte sequence that it cannot decode back.
2. **Strict Duplicate-Key Handling**:
   - When decoding a CBOR map containing duplicate keys into either a Go map or Go struct, the decoder retains the last duplicate entry, records the duplicated key, continues decoding, and returns a strict decoding error alongside the decoded object.
3. **Multi-Protocol `RawExtension` Negotiation and Transcoding**:
   - A `ContentType` string field on `RawExtension` records the IANA media type of `Raw` bytes (defaulting to `application/json` when empty).
   - If `ContentType` matches the target encoding, `Raw` bytes pass through verbatim; otherwise, the serializer transcodes `Raw` from `ContentType` to the target encoding.
   - `RawExtension` implements `UnstructuredConverter` so clients handling CBOR or JSON payloads can detect the format without forced transcoding on decode.

## Relevance to `developing-today/code`

- **Round-Trip Safety (`pkgs/id` Codecs)**: Enforcing that encoders never produce undecodable byte sequences and treating duplicate map keys as strict errors aligns directly with canonical encoding invariants in `pkgs/id`.
- **Content-Type Tagged Embedded Payloads**: Carrying an explicit media type on opaque embedded payloads allows zero-copy pass-through when encodings match and deterministic transcoding only at format boundaries.

## References

- Kubernetes Contributors, "KEP-4222: CBOR Serializer": https://www.kubernetes.dev/resources/keps/4222/
- Kubernetes Enhancements Tracking Issue #4222: https://github.com/kubernetes/enhancements/issues/4222
