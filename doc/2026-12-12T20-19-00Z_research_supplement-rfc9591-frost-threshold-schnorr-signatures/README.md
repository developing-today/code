# Track B Supplement (B100-B102): RFC 9591 FROST Two-Round Threshold Schnorr Signatures

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, PKI & Protocols) -- `B100`, `B101`, `B102`
- **Created**: 2026-12-12T20:19:00Z

## 1. Scope & Motivation

FROST (Flexible Round-Optimized Schnorr Threshold), standardized in RFC 9591
(IRTF CFRG, June 2024), enables a threshold `t-of-n` coalition of signers to
jointly produce a standard single-key Schnorr signature (such as RFC 8032
Ed25519) in **two network rounds** -- or one online round when Round 1 nonce
commitments are precomputed. Verifiers validate the resulting signature with
ordinary single-signer verification logic, unaware that signing was
distributed.

## 2. Two-Round Protocol & Roles (`B100`)

| Phase                         | Actors                                           | Outputs & State Rules                                                                                                                                                                                               |
| ----------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Round 1 (Commitment)**      | Each selected participant `P_i` (`>= t` signers) | Generates a fresh pair of secret nonces `(hiding_nonce, binding_nonce)` from secure randomness + public commitments `(D_i, E_i)`; stores nonces locally and sends commitments to the Coordinator                    |
| **Round 2 (Signature Share)** | Coordinator + participants `P_i`                 | Coordinator broadcasts `(message, commitment_list)`; each `P_i` computes binding factor via domain-separated hashes (`H1`..`H5`), produces its signature share `z_i`, and **immediately deletes** its stored nonces |
| **Aggregation**               | Coordinator (untrusted for unforgeability)       | Verifies each signature share against Round 1 commitments (identifying misbehaving signers) and aggregates them into a single standard Schnorr signature `(R, z)`                                                   |

- **Standardized Ciphersuites**: RFC 9591 defines prime-order group suites
  including `FROST(Ed25519, SHA-512)` (context string
  `"FROST-ED25519-SHA512-v1"`, producing RFC 8032 PureEdDSA-compatible
  signatures), `FROST(Ed448, SHAKE256)`, `FROST(ristretto255, SHA-512)`,
  `FROST(P-256, SHA-256)`, and `FROST(secp256k1, SHA-256)`.

## 3. Security Model & Nonce-Reuse Hazard (`B101`)

- **Dishonest Majority & Untrusted Coordinator**: An adversary controlling the
  Coordinator and up to `t - 1` signers cannot forge a valid signature (under
  the AOMDL assumption in the ROM); the Coordinator is trusted only for
  liveness/relaying, not unforgeability.
- **Strict Single-Use Nonces**: Reusing a Round 1 `(hiding_nonce, binding_nonce)`
  pair across two distinct signing invocations leaks the participant's long-term
  key share `sk_i`. Implementations MUST generate nonces from fresh secure
  randomness and erase them immediately upon computing Round 2 signature shares.
- **Authenticated Channels for Identifiable Abort**: While confidentiality is
  not required on the network channel, authenticated channels between signers
  and the Coordinator are needed to attribute invalid shares to specific
  misbehaving participants.

## 4. Operational Best Practices (`B102`)

- **Never Persist Nonces Across Crash-Replay**: If a signer process crashes
  mid-signing or restores from a VM snapshot, discard any uncommitted Round 1
  nonce pool rather than risking double-use.
- **Verify Shares Before Publishing**: Always verify individual Round 2 shares
  using Round 1 commitments so a single corrupted signer is detected and
  excluded rather than producing an invalid aggregate signature.

## 5. Primary References

- RFC 9591 -- The Flexible Round-Optimized Schnorr Threshold (FROST) Protocol for Two-Round Schnorr Signatures (IRTF CFRG, June 2024):
  https://www.rfc-editor.org/info/rfc9591/
  | Phase | Actors | Outputs & State Rules |
  | --- | --- | --- |
  | **Round 1 (Commitment)** | Each selected participant `P_i` (`>= t` signers) | Generates a fresh pair of secret nonces `(hiding_nonce, binding_nonce)` from secure randomness + public commitments `(D_i, E_i)`; stores nonces locally and sends commitments to the Coordinator |
  | **Round 2 (Signature Share)** | Coordinator + participants `P_i` | Coordinator broadcasts `(message, commitment_list)`; each `P_i` computes binding factor via domain-separated hashes (`H1`..`H5`), produces its signature share `z_i`, and **immediately deletes** its stored nonces |
  | **Aggregation** | Coordinator (untrusted for unforgeability) | Verifies each signature share against Round 1 commitments (identifying misbehaving signers) and aggregates them into a single standard Schnorr signature `(R, z)` |
