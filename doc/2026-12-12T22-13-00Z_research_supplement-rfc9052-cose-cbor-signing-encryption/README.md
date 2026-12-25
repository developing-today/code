# Track B Supplement (B106-B108): RFC 9052 CBOR Object Signing and Encryption (COSE) Structures & Security Rules

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, PKI & Protocols) -- `B106`, `B107`, `B108`
- **Created**: 2026-12-12T22:13:00Z

## 1. Scope & Motivation

JSON-based JOSE (`JWS`/`JWE`) incurs base64url expansion and verbose string
keys that are costly in constrained IoT devices, binary attestation tokens
(EAT), CBOR Web Tokens (CWT, RFC 8392), and WebAuthn/FIDO2 authenticators.
RFC 9052 (along with RFC 9053, obsoleting RFC 8152) defines **COSE (CBOR
Object Signing and Encryption)**, encoding compact binary signatures, MACs,
and authenticated encryption directly over CBOR arrays with integer header
labels.

## 2. Six Core COSE Message Structures & CBOR Tags (`B106`)

All COSE message objects are CBOR arrays whose first three elements are always
`(protected: bstr, unprotected: map, payload/ciphertext)`:

| CBOR Tag | Structure       | Semantics                                                                         |
| -------- | --------------- | --------------------------------------------------------------------------------- |
| **`18`** | `COSE_Sign1`    | Single-signer signed data object (`[protected, unprotected, payload, signature]`) |
| **`98`** | `COSE_Sign`     | Multi-signer signed data object carrying an array of `COSE_Signature` structs     |
| **`16`** | `COSE_Encrypt0` | Single-recipient encrypted object (implicit/shared key)                           |
| **`96`** | `COSE_Encrypt`  | Multi-recipient encrypted object with per-recipient key wrapping                  |
| **`17`** | `COSE_Mac0`     | Single-recipient MAC object without recipient list                                |
| **`97`** | `COSE_Mac`      | Multi-recipient MAC object                                                        |

## 3. Header Buckets & Canonical `Sig_structure` (`B107`)

- **`protected` vs `unprotected` Header Buckets**: The `protected` bucket is
  CBOR-encoded and wrapped in a `bstr` so its exact received bytes are
  cryptographically authenticated without re-serialization ambiguity; it MUST
  be empty if not covered by the cryptographic computation. The `unprotected`
  bucket is a plain CBOR map for non-authenticated hints (such as `kid` or
  `iv`). Per RFC 9052 Section 3.1, the algorithm identifier (`alg`) MUST be
  placed in `protected` whenever integrity protection is available.
- **Cross-Structure Substitution Prevention (`Sig_structure`)**: Signing and
  verification construct a canonical CBOR array (`Sig_structure`) beginning
  with a context text string -- `"Signature1"` for `COSE_Sign1` and
  `"Signature"` for `COSE_Sign`. Because the structure type is bound into the
  signed transcript, converting a `COSE_Sign1` into a `COSE_Sign` (or vice
  versa) fails signature verification.

## 4. Implementation Security Guidance (`B108`)

- **Sign Exact `protected` Bytes**: Verifiers MUST hash/verify the exact
  `protected` `bstr` bytes received on the wire rather than decoding and
  re-encoding the map (avoiding canonical-order fragility).
- **Reject Unprotected `alg` and Weak Defaults**: Verifiers should reject
  messages that supply `alg` only in the `unprotected` header when a protected
  bucket exists, and explicitly pin allowed algorithms (such as `ES256` = `-7`
  or `EdDSA` = `-8`) against the expected key type.

## 5. Primary References

- IETF RFC 9052 -- CBOR Object Signing and Encryption (COSE): Structures and Process (August 2022):
  https://www.rfc-editor.org/info/rfc9052/
- IANA Registry -- Concise Binary Object Representation (CBOR) Tags:
  https://www.iana.org/assignments/cbor-tags
  | CBOR Tag | Structure | Semantics |
  | --- | --- | --- |
  | **`18`** | `COSE_Sign1` | Single-signer signed data object (`[protected, unprotected, payload, signature]`) |
  | **`98`** | `COSE_Sign` | Multi-signer signed data object carrying an array of `COSE_Signature` structs |
  | **`16`** | `COSE_Encrypt0` | Single-recipient encrypted object (implicit/shared key) |
  | **`96`** | `COSE_Encrypt` | Multi-recipient encrypted object with per-recipient key wrapping |
  | **`17`** | `COSE_Mac0` | Single-recipient MAC object without recipient list |
  | **`97`** | `COSE_Mac` | Multi-recipient MAC object |
