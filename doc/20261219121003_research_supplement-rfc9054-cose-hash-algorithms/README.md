# Research Supplement: RFC 9054 COSE Hash Algorithms

- **Batch**: `21513-b394` (Track B, cells `B523-B525`)
- **Primary Source**: J. Schaad, "CBOR Object Signing and Encryption (COSE): Hash Algorithms," RFC 9054, August 2022 (<https://www.rfc-editor.org/info/rfc9054>)

## 1. Registered Hash Families

RFC 9054 registers COSE algorithm identifiers in the IANA "COSE Algorithms" registry for identifying objects (such as X.509 certificates in COSE-x509) and detached payloads:

- **SHA-1** (Table 1): Retained strictly for legacy/non-cryptographic filtering contexts.
- **SHA-2 Family** (Table 2): `SHA-256/64` (truncated 64-bit digest for compact non-cryptographic certificate selection), `SHA-256` (32-bit friendly), `SHA-384` and `SHA-512` (64-bit friendly), and `SHA-512/256` (64-bit speed at 256-bit security level).
- **SHAKE Family** (Table 3, FIPS 202): `SHAKE-128` (fixed 256-bit stored output) and `SHAKE-256` (fixed 512-bit stored output); no shorter truncated identifiers are defined.

## 2. "Filter Only" Policy and Hash Structure Guidance

- **`Filter Only` Registry Status**: RFC 9054 introduces the `Filter Only` value in the COSE Algorithms registry's `Recommended` column to mark hash functions (such as `SHA-1` or `SHA-256/64`) that MUST NOT be used where cryptographic collision resistance is required, only for narrowing candidate matches (e.g., selecting certificates later verified by public key).
- **Unambiguous Additional Data**: When hashing a payload alongside salt or processing metadata, RFC 9054 recommends fixed known lengths or CBOR array framing so byte boundaries remain unambiguous, and emphasizes BCP 201 algorithm agility.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9054 URL resolves.
