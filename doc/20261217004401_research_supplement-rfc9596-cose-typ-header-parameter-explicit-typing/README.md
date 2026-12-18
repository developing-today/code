# Research Supplement: RFC 9596 -- COSE `typ` (Type) Header Parameter

- **Batch**: `21513-b275`
- **Track / Cells**: Track B (`B364`-`B366`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Purpose: Bringing Explicit Typing to COSE

RFC 9596 (June 2024, Proposed Standard; M. B. Jones and O. Steele, IETF COSE Working Group) defines the **`typ` (type)** header parameter for CBOR Object Signing and Encryption (COSE, RFC 9052).

While COSE already defined `content type` (header label `3`) to describe the inner payload, it lacked an equivalent to the JOSE `typ` header parameter (RFC 7515 / RFC 7516) that declares the media type of the **complete COSE object** (such as a `COSE_Sign1` envelope). RFC 8725 Section 3.11 (JWT Best Current Practices) recommends explicit typing to prevent cross-protocol confusion attacks where a signed object issued for one purpose (for example, an attestation token) is replayed as a different token type under the same signing key.

## 2. IANA Registration and Wire Encoding

| Registry Field | Registered Value                                          |
| -------------- | --------------------------------------------------------- |
| Registry       | IANA `COSE Header Parameters`                             |
| Name           | `typ` (type)                                              |
| Label          | `16`                                                      |
| Value Type     | `uint` / `tstr`                                           |
| Value Registry | `CoAP Content-Formats` (`uint`) or `Media Types` (`tstr`) |
| Meaning        | Content type of the complete COSE object                  |

### Syntax Parity with `content type`

- The `typ` header parameter uses the exact same value syntax as the existing COSE `content type` parameter: either an unsigned integer (`uint`) from the IANA CoAP Content-Formats registry or a text string (`tstr`) media type from the IANA Media Types registry.
- To provide cryptographic protection against type-substitution attacks, producers place `typ` in the **protected header** bucket so the signature or MAC covers the declared object type.

## 3. Verifier and Protocol-Design Guidance

1. **Mandatory Expected-Type Check**: Verifiers accepting typed COSE structures (such as CWT profiles, Entity Attestation Tokens, or signed supply-chain envelopes) should require `typ` in the protected header and compare it against an allowlist of expected media types or CoAP Content-Format IDs before trusting claims.
2. **Distinguishing `typ` vs `content type`**: `typ` identifies the outer COSE object envelope (for example, `application/secevent+cwt` or a specific COSE profile), whereas `content type` identifies the encapsulated payload bytes inside the COSE structure.
3. **Key Separation Defense-in-Depth**: Explicit typing complements -- rather than replaces -- per-protocol key isolation.

## 4. Primary Sources

- [RFC 9596: CBOR Object Signing and Encryption (COSE) "typ" (type) Header Parameter](https://www.rfc-editor.org/info/rfc9596/)
- [IETF Datatracker: History for RFC 9596](https://datatracker.ietf.org/doc/rfc9596/history/)
