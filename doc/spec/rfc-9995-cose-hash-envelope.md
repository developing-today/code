# RFC 9995: CBOR Object Signing and Encryption (COSE) Hash Envelope

- **Document:** [RFC 9995](https://www.rfc-editor.org/info/rfc9995/)
- **DOI:** `10.17487/RFC9995`
- **Status:** Proposed Standard (IETF Standards Track)
- **Date:** July 2026
- **Working Group / Area:** CBOR Object Signing and Encryption (COSE) / Security Area (SEC)
- **Authors:** O. Steele, S. Lasker, H. Birkholz (Fraunhofer SIT)
- **Relationships:** Extends RFC 9052 (COSE Structures and Process)

## 1. Purpose and Scope

RFC 9995 defines three COSE header parameters that explicitly signal that a `COSE_Sign`, `COSE_Sign1`, `COSE_Mac`, or `COSE_Mac0` payload is the digest output of a cryptographic hash function rather than the raw preimage resource. Signaling the hash algorithm, preimage content type, and optional retrieval location in the protected header enables fast signature validation without transmitting or fetching large payloads (for example, Software Bills of Materials (SBOMs) or remote signing workflows) while preserving cryptographic agility.

`COSE_Encrypt` and `COSE_Encrypt0` are explicitly out of scope (Section 5.2).

## 2. Registered COSE Header Parameters (Sections 3 and 6)

Registered in the IANA **COSE Header Parameters** registry (`256..65535`, Specification Required per RFC 8126):

| Label | Name                                                      | Value Type    | Value Registry       | Placement Rules                                                | Semantics                                                                                                                                |
| ----- | --------------------------------------------------------- | ------------- | -------------------- | -------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `258` | `payload-hash-alg` (`payload_hash_alg`)                   | `int`         | COSE Algorithms      | MUST be in protected header; MUST NOT be in unprotected header | Hash algorithm used to compute the payload digest.                                                                                       |
| `259` | `preimage-content-type` (`payload_preimage_content_type`) | `uint / tstr` | CoAP Content-Formats | MAY be in protected header; MUST NOT be in unprotected header  | Content-format number (RFC 7252 Sec 12.3) or media-type string with optional parameters (RFC 9110 Sec 8.3) of the hashed preimage bytes. |
| `260` | `payload-location` (`payload_location`)                   | `tstr`        | (none)               | MAY be in protected header; MUST NOT be in unprotected header  | String or URI hint for retrieving the original preimage resource.                                                                        |

### 2.1 Mutual Exclusion with Label 3 (`content_type`)

- Label `3` (`content_type`) **MUST NOT** appear in either the protected or unprotected header of a Hash Envelope.
- Rationale: Label `3` describes the content format of the `payload` itself, whereas Label `259` describes the content format of the hashed preimage bytes. Prohibiting Label `3` prevents ambiguity between digest bytes and preimage bytes.

## 3. Normative CDDL Structure (Section 4)

```cddl
Hash_Envelope = #6.18(Hash_Envelope_as_COSE_Sign1)
Hash_Envelope_as_COSE_Sign1 = [
  protected: bstr .cbor Hash_Envelope_Protected_Header,
  unprotected: Hash_Envelope_Unprotected_Header,
  payload: bstr / nil,
  signature: bstr
]
Hash_Envelope_Protected_Header = {
  ? &(alg: 1) => int,
  &(payload_hash_alg: 258) => int,
  ? &(payload_preimage_content_type: 259) => uint / tstr,
  ? &(payload_location: 260) => tstr,
  * (int / tstr) => any
}
Hash_Envelope_Unprotected_Header = {
  * (int / tstr) => any
}
```

- Because hash digests are small, `payload` is typically carried inline (`bstr`), though detached payloads (`nil`, per RFC 9052) remain permitted.
- When signing a Hash Envelope (for example, `ES384` over a protected header with `258: -16` (SHA-256), `259: "application/spdx+json"`, and `260: "https://sbom.example/.../manifest.spdx.json"`), the signature covers the protected header and digest payload per RFC 9052 Section 4.4, binding the hash algorithm, preimage media type, and location hint to the digest.

## 4. Security Considerations (Section 5)

1. **Algorithm Strength Parity:** The signature/MAC hash algorithm combination is RECOMMENDED to be at least as strong as `payload-hash-alg` (for example, ECDSA P-256 with SHA-256 or stronger when signing a SHA-256 digest).
2. **Pre-Hash Algorithm Registration:** Any pre-hash algorithm used MUST be registered in the IANA `COSE Algorithms` registry and MUST be distinguishable from non-pre-hash variants.
3. **Optional Preimage Verification:** If `payload-location` is present and the verifier has network access, the verifier may fetch the preimage and recompute its digest with `payload-hash-alg` to confirm it matches `payload`. Offline verifiers must obtain the preimage out of band if preimage confirmation is required.
