# Track B Supplement (B94-B96): RFC 9497 Oblivious Pseudorandom Functions (OPRF, VOPRF, POPRF)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Applied Cryptography & Security Protocols) -- `B94`, `B95`, `B96`
- **Created**: 2026-12-12T17:34:00Z

## 1. Scope & Motivation

An Oblivious Pseudorandom Function (OPRF) lets a client and server jointly
evaluate `F(k, x)` where the client learns the PRF output without learning the
server's private key `k`, and the server learns neither the client's input `x`
nor the output `F(k, x)`. RFC 9497 (IRTF CFRG, December 2023) standardizes
OPRF, Verifiable OPRF (VOPRF), and Partially Oblivious PRF (POPRF) protocols
over prime-order elliptic-curve groups (such as `ristretto255`, `decaf448`,
P-256, P-384, and P-521).

## 2. Protocol Modes: `OPRF` vs `VOPRF` vs `POPRF` (`B94`)

| Mode                              | Evaluated Function        | Verifiability & Public Context                                                                                                                     | Representative Applications                                         |
| --------------------------------- | ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| **`OPRF` (Base)**                 | `F(k, x)`                 | Server does not prove key consistency; lowest bandwidth and computation                                                                            | OPAQUE asymmetric PAKE, privacy-preserving password stores          |
| **`VOPRF` (Verifiable)**          | `F(k, x)` + DLEQ proof    | Server proves evaluation used the private key `k` matching a known public key `pkS`, preventing silent per-client key-tagging attacks              | Privacy Pass anonymous tokens, password-protected threshold schemes |
| **`POPRF` (Partially Oblivious)** | `F(k, x, y)` + DLEQ proof | Binds a **public shared input `y`** (e.g., expiration epoch or metadata tag) alongside private input `x`, while remaining verifiable against `pkS` | Time-bounded anonymous tokens and metadata-scoped issuance          |

## 3. Blind-Evaluate-Finalize Flow & Prime-Order Group Requirements (`B95`)

1. **Client Blind**: Maps input `x` to a group element using RFC 9380
   `HashToGroup` (with ciphersuite-specific DST), samples a random scalar
   `blind`, and sends `blindedElement = blind * inputElement` to the server.
2. **Server BlindEvaluate**: Computes `evaluatedElement = skS * blindedElement`
   (in `VOPRF`/`POPRF`, also attaches a zero-knowledge Discrete Logarithm
   Equality / DLEQ proof binding `evaluatedElement` to `pkS`).
3. **Client Finalize**: Verifies the DLEQ proof (if verifiable mode), unblinds
   via `unblindedElement = inverse(blind) * evaluatedElement`, and hashes the
   transcript (input `x`, optional public info `y`, and `unblindedElement`) to
   derive the final PRF output bytes.

- **Prime-Order Group Invariant**: Operating in a prime-order group (e.g.,
  `ristretto255` or NIST prime-order curves) eliminates small-subgroup
  confinement attacks that could otherwise leak bits of `skS` or break
  obliviousness.

## 4. Security & Operational Considerations (`B96`)

- **Key-Tagging Mitigation**: Without verifiability (`OPRF` base mode), a
  malicious server could rotate `k` per user to link unblinded tokens back to
  issuance sessions; any unlinkable token protocol (such as Privacy Pass) MUST
  use `VOPRF` or `POPRF` with a widely audited public key `pkS`.
- **Single-Use Blinds & Domain Separation**: Clients MUST sample a fresh
  cryptographically random `blind` scalar for every evaluation and enforce
  strict ciphersuite/mode domain separation so transcripts cannot be replayed
  across `OPRF`, `VOPRF`, and `POPRF` modes.

## 5. Primary References

- RFC 9497 -- Oblivious Pseudorandom Functions (OPRFs) Using Prime-Order Groups (IRTF CFRG, December 2023):
  https://www.rfc-editor.org/info/rfc9497/
  | Mode | Evaluated Function | Verifiability & Public Context | Representative Applications |
  | --- | --- | --- | --- |
  | **`OPRF` (Base)** | `F(k, x)` | Server does not prove key consistency; lowest bandwidth and computation | OPAQUE asymmetric PAKE, privacy-preserving password stores |
  | **`VOPRF` (Verifiable)** | `F(k, x)` + DLEQ proof | Server proves evaluation used the private key `k` matching a known public key `pkS`, preventing silent per-client key-tagging attacks | Privacy Pass anonymous tokens, password-protected threshold schemes |
  | **`POPRF` (Partially Oblivious)** | `F(k, x, y)` + DLEQ proof | Binds a **public shared input `y`** (e.g., expiration epoch or metadata tag) alongside private input `x`, while remaining verifiable against `pkS` | Time-bounded anonymous tokens and metadata-scoped issuance |
