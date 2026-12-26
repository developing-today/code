# RFC 9921: COSE Header Parameter for Timestamp Tokens as Defined in RFC 3161

## 1. Document Metadata

- **RFC Number:** RFC 9921
- **Title:** CBOR Object Signing and Encryption (COSE) Header Parameter for Timestamp Tokens as Defined in RFC 3161
- **Authors:** H. Birkholz (Fraunhofer SIT), T. Fossati (Linaro), M. Riechert (Microsoft)
- **Published:** February 2026
- **Category:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** COSE Working Group / Security Area (SEC)
- **DOI:** `10.17487/RFC9921`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9921/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 2. Overview and Scope

RFC 9921 defines two COSE (RFC 9052) header parameters that carry DER-encoded RFC 3161 `TimeStampToken` (TST) structures (Cryptographic Message Syntax per RFC 5652) wrapped inside a CBOR byte string (`bstr`, Major Type 2). The parameters apply to `COSE_Sign` and `COSE_Sign1` messages and support two distinct temporal attestation modes:

1. **Timestamp, Then COSE (`3161-ttc`):** Proves the COSE payload existed at or before the timestamp, prior to COSE signing (used in notarizing signed statements for transparency services).
2. **COSE, Then Timestamp (`3161-ctt`):** Proves the COSE signature existed at or before the timestamp, after COSE signing (used for long-term signature validation after signing certificate expiration).

## 3. Registered COSE Header Parameters

| Name       | IANA COSE Label | Value Type | Header Bucket      | Mode                       | Imprint Input                                                                     |
| ---------- | --------------- | ---------- | ------------------ | -------------------------- | --------------------------------------------------------------------------------- |
| `3161-ttc` | `269`           | `bstr`     | Protected Header   | Timestamp, Then COSE (TTC) | Raw COSE `payload` bytes (excluding CBOR `bstr` framing)                          |
| `3161-ctt` | `270`           | `bstr`     | Unprotected Header | COSE, Then Timestamp (CTT) | CBOR-encoded `signature` field (`COSE_Sign1`) or `signatures` array (`COSE_Sign`) |

- **Encoding:** The value of both parameters is a CBOR `bstr` containing the raw DER-encoded RFC 3161 `TimeStampToken`.
- **Hash Algorithm Alignment:** The hash algorithm used in `TSTInfo.messageImprint.hashAlgorithm` SHOULD match the hash algorithm used by the COSE signing operation.

## 4. Mode Semantics and MessageImprint Construction

### 4.1 Timestamp, Then COSE (`3161-ttc`, Sections 2.2 and 3.2)

- **Workflow:** The signer obtains an RFC 3161 `TimeStampToken` over the payload before computing the COSE signature, then places the token in the **protected** header under label `269` so the COSE signature covers the timestamp token.
- **Imprint Calculation:** `MessageImprint.hashedMessage` MUST be the digest of the **raw COSE payload bytes**, excluding any CBOR `bstr` header/wrapping bytes.
- **Primary Use Case:** Notarizing signed statements in transparency services and attestation logs.

### 4.2 COSE, Then Timestamp (`3161-ctt`, Sections 2.1 and 3.1)

- **Workflow:** The signer computes the COSE signature first, requests an RFC 3161 `TimeStampToken` over the resulting signature encoding, and attaches the token in the **unprotected** header under label `270`.
- **Imprint Calculation:**
  - For **`COSE_Sign1`**: `MessageImprint.hashedMessage` MUST be the digest of the **CBOR-encoded `signature` field**, explicitly **including** its CBOR `bstr` heading bytes (for example, `0x5840` for a 64-byte signature).
  - For **`COSE_Sign`**: `MessageImprint.hashedMessage` MUST be the digest of the **CBOR-encoded `signatures` array** (including CBOR array framing).
- **Primary Use Case:** Long-term signature verification after the original signing certificate has expired.

## 5. Verification Requirements (Section 4)

A verifier processing `3161-ttc` or `3161-ctt` MUST:

1. Validate the COSE structure and cryptographic signature according to RFC 9052.
2. Parse and validate the DER-encoded RFC 3161 `TimeStampToken` (CMS `SignedData` per RFC 5652 and `TSTInfo` per RFC 3161) against trusted Time Stamping Authority (TSA) roots.
3. Recompute the expected `MessageImprint` over the exact byte sequence mandated by the parameter mode (`3161-ttc` raw payload bytes vs. `3161-ctt` CBOR-encoded `signature` / `signatures`) using `TSTInfo.messageImprint.hashAlgorithm`.
4. Confirm exact byte-for-byte equality with `TSTInfo.messageImprint.hashedMessage`.

## 6. Security Considerations (Sections 5 and 5.1)

- **No Cross-Mode Confusion:** Implementations MUST maintain distinct verification logic for `3161-ttc` and `3161-ctt`. A verifier MUST NOT treat a `3161-ttc` payload timestamp as proof of when the COSE signature was created; doing so could allow an attacker with a compromised or revoked key to forge a signature over an older timestamped payload and pass revocation-time checks.
- **Unprotected Header Integrity (`3161-ctt`):** Because `3161-ctt` resides in the COSE unprotected header, an intermediary can strip or replace the timestamp token without invalidating the outer COSE signature. Systems relying on `3161-ctt` require transit or at-rest integrity protection where stripping or substitution is a threat.
- **Payload Privacy (`3161-ttc`):** Sending a payload digest to a TSA can allow correlation or dictionary probing on low-entropy payloads; applications requiring privacy may need out-of-scope nonce armoring.
- **Clock Manipulation:** Manipulating a relying party's local clock can disrupt CMS certificate and timestamp validity window checks, creating a denial-of-service vector.

## 7. Implementation Checklist for Repo Consumers

- Register and dispatch COSE header labels `269` (`3161-ttc`, protected) and `270` (`3161-ctt`, unprotected) strictly as CBOR `bstr`.
- Enforce exact `MessageImprint` framing boundaries: exclude CBOR `bstr` prefix for `3161-ttc`; include CBOR `bstr` / array framing for `3161-ctt`.
- Never accept `3161-ttc` as evidence of signature creation time during certificate revocation or expiration checks.
