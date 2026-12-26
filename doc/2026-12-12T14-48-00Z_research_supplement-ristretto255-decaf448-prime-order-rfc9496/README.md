# Track B Supplement (B85-B87): Ristretto255 & Decaf448 Prime-Order Groups (RFC 9496)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, Identity & Protocol Security) -- `B85`, `B86`, `B87`
- **Created**: 2026-12-12T14:48:00Z

## 1. Scope & Motivation

High-speed Edwards curves such as Curve25519 (cofactor 8) and edwards448
(cofactor 4) do not have prime order. Higher-level cryptographic protocols --
including threshold signatures (FROST, RFC 9591), PAKEs, blind signatures, and
zero-knowledge proofs -- are typically proved secure over a **prime-order
group**. Bolting ad-hoc cofactor-clearing tweaks onto non-prime-order curves
repeatedly produces subtle vulnerabilities (such as double-spend/octuple-spend
bugs and singleton-vs-batch verification divergence). RFC 9496 defines
`ristretto255` and `decaf448` as thin, prime-order group abstractions built on
top of Curve25519 and edwards448.

## 2. Prime-Order Abstraction & Canonical Encodings (`B85`)

| Group              | Underlying Curve        | Encoded Element / Scalar Size                                                            | Security Property                                                              |
| ------------------ | ----------------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| **`ristretto255`** | Curve25519 (cofactor 8) | 32-byte element encoding; 32-byte little-endian scalar (same scalar field as Curve25519) | Eliminates cofactor-8 torsion ambiguity via quotient-group equivalence classes |
| **`decaf448`**     | edwards448 (cofactor 4) | 56-byte element encoding; 56-byte little-endian scalar (same scalar field as edwards448) | Eliminates cofactor-4 torsion ambiguity with ~224-bit security margin          |

Core RFC 9496 guarantees:

- **Unique Reversible Encoding**: Every abstract group element has a single
  canonical byte encoding. Decoding validates canonical form directly and
  rejects non-canonical or invalid encodings without requiring callers to
  remember explicit small-subgroup checks.
- **Opaque Internal Representation**: Each abstract group element has multiple
  equivalent internal curve-point representations. Equality MUST be tested with
  the RFC 9496 `Equals` check, never by comparing raw curve coordinates.
- **One-Way Hash-to-Group Map**: Both groups specify a uniform map from fixed-
  length byte strings (64 bytes for `ristretto255`, 112 bytes for `decaf448`)
  to valid group elements suitable for hash-to-group and oblivious protocols.

## 3. API Boundaries & Implementation Hygiene (`B86`)

- **Opaque Element Type**: Per RFC 9496 Section 6, implementations SHOULD expose
  an opaque group-element type and MUST NOT expose underlying curve points or
  field coordinates in external APIs.
- **Strict Construction Invariant**: Group elements MUST be constructed only via
  validated `Decode`, the one-way hash-to-group map, or group operations on
  existing valid elements -- never by casting arbitrary curve points.
- **Avoid Decode/Encode Thrashing**: Hold elements in their opaque internal
  representation across multi-step scalar multiplications and additions,
  encoding to wire bytes only at protocol boundaries.
- **Constant-Time Primitives**: Implement `IS_NEGATIVE`, `CT_EQ`, `CT_ABS`, and
  `Equals` in constant time to avoid timing side-channels on sensitive scalars
  or elements.

## 4. When to Choose RFC 9496 Over Raw Curve25519 / Ed25519 (`B87`)

- Choose **`ristretto255` / `decaf448`** when implementing custom or advanced
  protocols (FROST threshold signing, OPAQUE/CPace PAKE, Bulletproofs, VOPRFs,
  anonymous credentials) whose security proofs assume a prime-order group.
- Keep **RFC 7748 X25519 / RFC 8032 Ed25519** when interoperability with
  existing TLS, SSH, or standard EdDSA verifiers is required, since RFC 9496
  wire encodings are intentionally distinct from raw Ed25519 points.

## 5. Primary References

- IRTF CFRG RFC 9496 -- The `ristretto255` and `decaf448` Groups:
  https://datatracker.ietf.org/doc/rfc9496/
- IRTF CFRG RFC 9591 -- FROST Two-Round Schnorr Threshold Signatures (using `ristretto255`):
  https://datatracker.ietf.org/doc/rfc9591/
  | Group | Underlying Curve | Encoded Element / Scalar Size | Security Property |
  | --- | --- | --- | --- |
  | **`decaf448`** | edwards448 (cofactor 4) | 56-byte element encoding; 56-byte little-endian scalar (same scalar field as edwards448) | Eliminates cofactor-4 torsion ambiguity with ~224-bit security margin |
