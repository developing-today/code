# Track B Supplement (B73-B75): Ed25519 (RFC 8032) -- Cofactored Verification, FIPS 186-5 & ZIP-215 Semantics

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, PKI, Auth Protocols & Key Management) -- `B73`, `B74`, `B75`
- **Created**: 2026-12-12T10:13:00Z

## 1. Scope & Motivation

Ed25519 (RFC 8032) provides deterministic signing with compact 32-byte public
keys and 64-byte signatures, eliminating nonce-reuse failures common in ECDSA.
However, RFC 8032 intentionally leaves room between two verification equations
and several edge-case encoding checks (small-order points, non-canonical
encodings, torsion components). In consensus, audit-log, or multi-implementation
systems, two libraries that both claim RFC 8032 compliance can disagree on the
validity of edge-case signatures unless validation semantics are explicitly
pinned.

## 2. Verification Equations & Validation Semantics (`B73`)

| Dimension                             | Cofactor-Less (`[S]B = R + [k]A`)                                          | Cofactored (`[8][S]B = [8]R + [8][k]A`)                                                                              |
| ------------------------------------- | -------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| **RFC 8032 Status**                   | Allowed as "sufficient, but not required"                                  | Primary group equation (`2^c = 8` for Ed25519)                                                                       |
| **FIPS 186-5 & Batch Verification**   | Incompatible with batch verification and modern lattice-reduction speedups | Explicitly required by FIPS 186-5 and required for sound batch verification                                          |
| **Mutual Compatibility**              | Edge-case signatures exist that pass one equation and fail the other       | Must be standardized uniformly across all verifiers in a protocol                                                    |
| **Scalar Range Check (`0 <= S < L`)** | Mandatory -- prevents signature malleability (`S + L`)                     | Mandatory -- prevents signature malleability (`S + L`)                                                               |
| **Canonical Point Encoding**          | Required by RFC 8032 and FIPS 186-5                                        | Accepted under ZIP-215 (which aligns individual and batch verification); rejected under strict RFC 8032 / FIPS 186-5 |

Primary references:

- IETF RFC 8032 -- Edwards-Curve Digital Signature Algorithm (EdDSA): https://www.rfc-editor.org/info/rfc8032/
- Oasis Protocol ADR 0009 -- Ed25519 Signature Verification Semantics (RFC 8032, FIPS 186-5, ZIP-215): https://docs.oasis.io/adrs/0009-ed25519-semantics

## 3. Consensus & Implementation Pitfalls (`B74`)

- **Mixed Verifier Divergence**: Pairing a cofactor-less verifier (e.g., an
  older single-sig library) with a cofactored batch verifier allows an attacker
  to craft a signature that passes one node and fails another, causing chain
  splits or audit-log verification failures.
- **Unchecked `S >= L` Malleability**: Failing to reject non-canonical `S`
  values (`S >= L`) lets an adversary mutate a valid signature into a second
  valid byte string for the same message, breaking deduplication keyed on
  signature bytes.
- **Small-Order Public Keys & `R` Points**: Under cofactored verification,
  accepting small-order `A` or `R` without explicit policy can yield unexpected
  cross-message acceptance for degenerate keys unless protocols explicitly pick
  and document strict vs. ZIP-215 semantics.

## 4. Ed25519 Verification Guidelines for ID (`B75`)

1. **Pin One Exact Verification Profile Across Every Service**: Standardize on
   either FIPS 186-5 / strict RFC 8032 or ZIP-215 across all Rust and non-Rust
   verifiers (for example, `ed25519-dalek` `verify_strict` vs. batch-compatible
   ZIP-215 rules) and test cross-library vectors in CI.
2. **Never Use Raw Signature Bytes as a Canonical Unique ID Without Strict
   Checks**: Always enforce `0 <= S < L` and prefer hashing the signed payload
   or canonical envelope rather than trusting signature uniqueness alone.
3. **Require Cofactored Verification Whenever Batch Verification Is Used**:
   Never mix single-signature cofactor-less checks with batch verification in
   the same trust boundary.
   | Dimension | Cofactor-Less (`[S]B = R + [k]A`) | Cofactored (`[8][S]B = [8]R + [8][k]A`) |
   | --- | --- | --- |
   | **RFC 8032 Status** | Allowed as "sufficient, but not required" | Primary group equation (`2^c = 8` for Ed25519) |
   | **FIPS 186-5 & Batch Verification** | Incompatible with batch verification and modern lattice-reduction speedups | Explicitly required by FIPS 186-5 and required for sound batch verification |
   | **Mutual Compatibility** | Edge-case signatures exist that pass one equation and fail the other | Must be standardized uniformly across all verifiers in a protocol |
   | **Scalar Range Check (`0 <= S < L`)** | Mandatory -- prevents signature malleability (`S + L`) | Mandatory -- prevents signature malleability (`S + L`) |
   | **Canonical Point Encoding** | Required by RFC 8032 and FIPS 186-5 | Accepted under ZIP-215 (which aligns individual and batch verification); rejected under strict RFC 8032 / FIPS 186-5 |
