# RFC 9338 (STD 96): COSE Version 2 Countersignatures and Countersign_structure

- **Track / Matrix Cells**: Track C (`C358`-`C360`)
- **Batch**: `21513-b271` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 9338: CBOR Object Signing and Encryption (COSE): Countersignatures](https://www.rfc-editor.org/info/rfc9338/)
  - [STD 96 Subseries (RFC 9052, RFC 9338)](https://www.rfc-editor.org/info/std96/)
  - [RFC Editor COSE Subject Index](https://www.rfc-editor.org/subjects/cose/)

## 1. Scope and Role in STD 96

RFC 9338 (published December 2022 as part of Internet Standard STD 96, updating RFC 9052) defines version 2 countersignatures for CBOR Object Signing and Encryption (COSE). A countersignature enables a second party -- such as a notary, timestamp authority, or transparency witness -- to attest to an existing COSE structure (`COSE_Sign`, `COSE_Sign1`, `COSE_Encrypt`, `COSE_Encrypt0`, `COSE_Mac`, or `COSE_Mac0`) without modifying its protected payload or primary signature bytes.

## 2. Version 2 Header Parameters and Forms

IANA registers two unprotected COSE header parameters for version 2 countersignatures:

| Header Parameter              | Label | Form                                   | Capabilities                                                                                                                           |
| ----------------------------- | ----: | -------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `Countersignature version 2`  |  `11` | Full (`COSE_Countersignature`)         | Mirrors `COSE_Signature` with protected headers, unprotected headers, and signature bytes; supports one or multiple countersignatures. |
| `Countersignature0 version 2` |  `12` | Abbreviated (`COSE_Countersignature0`) | Carries only raw signature bytes as a `bstr`; omits signer protected headers (`sign_protected`).                                       |

Because labels `11` and `12` live in the unprotected header map, adding or stripping a countersignature does not invalidate the primary object's protected header serialization.

## 3. Canonical Signing Input (`Countersign_structure`)

Both signing and verification construct a canonical CBOR array (`Countersign_structure`) and encode it as a deterministic byte string (`ToBeSigned`):

1. `context`: text string identifying the countersignature context (e.g., `"CounterSignatureV2"` or `"CounterSignature0V2"`).
2. `body_protected`: serialized protected header attributes of the target COSE object encoded as `bstr` (zero-length `bstr` if empty).
3. `sign_protected`: serialized protected header attributes from the countersigner structure encoded as `bstr` (omitted for `Countersignature0V2`).
4. `external_aad`: externally supplied authenticated data (`bstr`, zero-length if none).
5. `payload`: target content or ciphertext `bstr` from the enclosing COSE structure.
6. `other_fields`: additional fields (such as the primary signature or authentication tag) required to bind the countersignature to the target COSE structure.

## 4. Security Boundaries and Cryptographic Caveats

- **Countersigning Encrypted or MACed Objects**: RFC 9338 warns that countersigning ciphertext (`COSE_Encrypt` / `COSE_Encrypt0`) does not prevent multi-key decryption collisions where two different keys produce valid authentication tags over distinct plaintexts.
- **Truncated Tag Strength**: Countersigning a `COSE_Mac` using AES-MAC (128-bit or larger key) inherits at most 64 bits of integrity protection; countersigning a `COSE_Encrypt` using `AES-CCM-16-64-128` inherits at most 32 bits of integrity protection.
- **Verification Discipline**: Verifiers must reconstruct `Countersign_structure` strictly from the parsed enclosing object fields and reject malformed unprotected parameter encodings before invoking the signature verification primitive.

## 5. Implementation Checklist for Codebase Adoption

- Parse header labels `11` and `12` exclusively from the unprotected header bucket; reject them if placed in protected headers.
- Enforce deterministic CBOR encoding when serializing `Countersign_structure` into `ToBeSigned`.
- Require explicit policy allowlists before trusting countersignatures over encrypted or short-tag MAC structures.
  | Header Parameter | Label | Form | Capabilities |
  |---|---:|---|---|
  | `Countersignature version 2` | `11` | Full (`COSE_Countersignature`) | Mirrors `COSE_Signature` with protected headers, unprotected headers, and signature bytes; supports one or multiple countersignatures. |
  | `Countersignature0 version 2` | `12` | Abbreviated (`COSE_Countersignature0`) | Carries only raw signature bytes as a `bstr`; omits signer protected headers (`sign_protected`). |
