# Track B Supplement (B97-B99): RFC 9381 Verifiable Random Functions (ECVRF) & Uniqueness Guarantees

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, PKI & Protocols) -- `B97`, `B98`, `B99`
- **Created**: 2026-12-12T19:10:00Z

## 1. Scope & Motivation

A Verifiable Random Function (VRF) is the public-key analogue of a keyed
cryptographic hash: given a private key `SK` and an input `alpha`, the holder
computes a pseudorandom output `beta` together with a proof `pi` that anyone
holding the public key `PK` can verify. RFC 9381 (IRTF CFRG, August 2023)
standardizes RSA-FDH-VRF and Elliptic-Curve VRF (ECVRF) constructions used in
DNSSEC NSEC5, leader election, and tamper-evident randomness beacons.

## 2. Formal Security Properties & ECVRF API (`B97`)

| Property                 | Security Guarantee                                                                                                  | Implementation Requirement                                                                                                                                         |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Uniqueness**           | For any fixed `PK` and `alpha`, at most one valid `beta` exists -- the key holder cannot "reroll" outputs           | Bind `Gamma` into the challenge hash `c = Hash(Y, H, Gamma, U, V)` and enable `validate_key = TRUE` in `ECVRF_verify` for _full uniqueness_ under malicious keys   |
| **Collision Resistance** | Computationally infeasible to find distinct inputs `alpha_1 != alpha_2` mapping to the same `beta`                  | Full collision resistance requires `validate_key = TRUE` during verification                                                                                       |
| **Pseudorandomness**     | Without `pi` (and without `SK`), `beta` is indistinguishable from uniform random even given outputs on other inputs | Use high-entropy key generation and RFC 9380 hash-to-curve suites (`ECVRF-EDWARDS25519-SHA512-ELL2`, `ECVRF-P256-SHA256-SSWU`) for constant-time `encode_to_curve` |

- **Three Core Operations**:
  1. `ECVRF_prove(SK, alpha) -> pi`: hashes `alpha` to curve point `H`,
     computes `Gamma = x * H`, generates deterministic nonce `k`, and outputs
     `pi = (Gamma, c, s)`.
  2. `ECVRF_proof_to_hash(pi) -> beta`: derives `beta` solely from
     `Hash(domain_separators || cofactor * Gamma || ...)`, independent of `k`.
  3. `ECVRF_verify(PK, pi, alpha) -> VALID(beta) | INVALID`: recomputes
     `U = s*B - c*Y` and `V = s*H - c*Gamma` and checks `c == c'`.

## 3. Malicious Key Generation & Input-Secrecy Pitfalls (`B98`)

- **Omitting `Gamma` or Key Validation Breaks Uniqueness**: If an
  implementation omits `Gamma` from the challenge hash `c`, or skips public-key
  validation (`validate_key = FALSE`) on curves with cofactors, a malicious
  prover can forge multiple valid proofs for the same `alpha` or bias
  committee-selection lotteries.
- **Proofs Provide No Secrecy for `alpha`**: Per RFC 9381 Section 7.6, the
  proof `pi` is _not_ designed to hide the input `alpha`. Anyone knowing `PK`
  and `pi` can run an offline dictionary attack to test candidate `alpha`
  values; never feed low-entropy PII directly as `alpha` without salting or
  blinding.

## 4. Operational Best Practices (`B99`)

- **Prefer Constant-Time Hash-to-Curve Suites**: Choose
  `ECVRF-EDWARDS25519-SHA512-ELL2` or `ECVRF-P256-SHA256-SSWU` over legacy
  try-and-increment (`TAI`) suites when `alpha` timing side channels matter.
- **Always Enable `validate_key` on Untrusted Public Keys**: Whenever `PK` is
  supplied by an untrusted peer (e.g., permissionless validators), enforce
  `validate_key = TRUE` in `ECVRF_verify` to guarantee full uniqueness and
  full collision resistance.

## 5. Primary References

- RFC 9381 -- Verifiable Random Functions (VRFs) (IRTF CFRG, August 2023):
  https://www.rfc-editor.org/info/rfc9381/
- NCC Group -- Rigging the Vote: Uniqueness in Verifiable Random Functions (May 2023):
  https://www.nccgroup.com/research/rigging-the-vote-uniqueness-in-verifiable-random-functions/
  | Property | Security Guarantee | Implementation Requirement |
  | --- | --- | --- |
  | **Uniqueness** | For any fixed `PK` and `alpha`, at most one valid `beta` exists -- the key holder cannot "reroll" outputs | Bind `Gamma` into the challenge hash `c = Hash(Y, H, Gamma, U, V)` and enable `validate_key = TRUE` in `ECVRF_verify` for _full uniqueness_ under malicious keys |
  | **Collision Resistance** | Computationally infeasible to find distinct inputs `alpha_1 != alpha_2` mapping to the same `beta` | Full collision resistance requires `validate_key = TRUE` during verification |
  | **Pseudorandomness** | Without `pi` (and without `SK`), `beta` is indistinguishable from uniform random even given outputs on other inputs | Use high-entropy key generation and RFC 9380 hash-to-curve suites (`ECVRF-EDWARDS25519-SHA512-ELL2`, `ECVRF-P256-SHA256-SSWU`) for constant-time `encode_to_curve` |
  proof `pi` is _not_ designed to hide the input `alpha`. Anyone knowing `PK`
