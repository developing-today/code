# Research Supplement: RFC 9382 -- SPAKE2, a Password-Authenticated Key Exchange (PAKE)

- **Track / Cells**: Track B (`B343`-`B345`)
- **Batch**: `21513-b259`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

RFC 9382 (IRTF CFRG, published September 2023; authors Watson Ladd and Benjamin Kaduk) specifies **SPAKE2**, a balanced (symmetric) Password-Authenticated Key Exchange (PAKE) protocol. SPAKE2 allows two parties sharing a low-entropy password-derived scalar `w` to establish high-entropy session keying material without exposing `w` to offline dictionary attacks and without requiring runtime hash-to-curve operations during each execution.

## 2. Protocol Mechanics and Wire Flow

1. **Blinded Ephemeral Shares**:
   - Party `A` chooses a uniform random scalar `x` in `[0, p)`, computes `X = x*P`, and transmits `pA = w*M + X` to `B`.
   - Party `B` chooses a uniform random scalar `y` in `[0, p)`, computes `Y = y*P`, and transmits `pB = w*N + Y` to `A`.
   - `M` and `N` are fixed, nothing-up-my-sleeve group generators (with a symmetric variant where `M = N`).
2. **Cofactor Multiplication and Quotient-Group Value `K`**:
   - `A` computes `K = h * x * (pB - w*N)` and `B` computes `K = h * y * (pA - w*M)`, where `h` is the group cofactor.
   - Multiplying by `h` projects the result into the prime-order subgroup, defending against small-subgroup confinement attacks.
   - `K` MUST NOT be output directly as the final session key; both parties must derive keys from the full protocol transcript.
3. **Transcript Construction (`TT`) and Key Derivation**:
   - `TT = len(A) || A || len(B) || B || len(pA) || pA || len(pB) || pB || len(K) || K || len(w) || w`.
   - `w` is encoded as a fixed-length big-endian integer padded to the byte length of `p`, preventing timing side channels based on `len(w)`.
   - Identity strings `A` and `B` may be zero-length only when identities are implicit in the enclosing application; omitting explicit identities otherwise risks unknown key-share (UKS) attacks.
   - From `Hash(TT)` and the KDF, both parties derive the main shared key `Ke` plus two directional confirmation keys `KcA` and `KcB`.
4. **Mutual Key Confirmation**:
   - `A` sends `cA = MAC(KcA, TT)` to `B`, and `B` sends `cB = MAC(KcB, TT)` to `A`.
   - Both sides verify the received MAC in constant time before accepting `Ke`.

## 3. Security Constraints and Architectural Trade-Offs

- **Mandatory Group Membership Validation**: Implementations MUST deserialize and validate that received points (`pA`, `pB`) belong to the target group `G`, aborting immediately on invalid encodings.
- **Uniform Scalar Sampling and Non-Reuse**: Ephemeral scalars `x` and `y` MUST be sampled uniformly (rejection sampling recommended) and MUST NEVER be reused across sessions; reuse enables dictionary attacks against `w`.
- **Constant-Time Point Arithmetic**: Scalar multiplication and point decoding MUST run in constant time independent of scalar bit length or value.
- **Balanced vs. Augmented PAKE**: SPAKE2 is a balanced PAKE (both endpoints hold password-equivalent `w`). If server-side compromise resistance (asymmetric/augmented PAKE) is required, RFC 9382 directs deployments to augmented protocols such as OPAQUE (CFRG).

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216164502_research_supplement-rfc9382-spake2-pake-transcript-key-confirmation/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- RFC 9382: SPAKE2, a Password-Authenticated Key Exchange (`https://www.rfc-editor.org/info/rfc9382/`)
- IETF Datatracker archive (`draft-irtf-cfrg-spake2-18`): `https://datatracker.ietf.org/doc/draft-irtf-cfrg-spake2/18/`
