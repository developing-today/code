# Track B Supplement (B112-B114): RFC 7748 X25519 & X448 ECDH -- Clamping, Low-Order Points & All-Zero Check

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, PKI, Signatures & Protocols) -- `B112`, `B113`, `B114`
- **Created**: 2026-12-13T00:40:00Z

## 1. Scope & Motivation

RFC 7748 (IRTF CFRG, January 2016) specifies the **X25519** (Curve25519,
~128-bit security over `2^255 - 19`) and **X448** (Curve448, ~224-bit security
over `2^448 - 2^224 - 1`) Diffie-Hellman key agreement functions on Montgomery
curves. Both functions accept arbitrary 32-byte or 56-byte byte strings and run
in constant time via the Montgomery ladder, eliminating classic invalid-curve
and twist attacks -- but callers still make recurring protocol mistakes around
all-zero outputs, key derivation, and key reuse.

## 2. Wire Encoding & Scalar Clamping (`B112`)

| Function   | Prime Field             | Key / Output Length | Cofactor | Little-Endian Encoding Rules               |
| ---------- | ----------------------- | ------------------- | -------- | ------------------------------------------ |
| **X25519** | `p = 2^255 - 19`        | 32 bytes            | `8`      | Unused MSB of `u`-coordinate masked to `0` |
| **X448**   | `p = 2^448 - 2^224 - 1` | 56 bytes            | `4`      | Full 448 bits used                         |

- **Scalar Clamping**: Before scalar multiplication, RFC 7748 clears the low
  bits of the scalar (making it a multiple of the cofactor `8` or `4`) and sets
  a fixed high bit, ensuring constant-time ladder execution and clearing
  small-subgroup components.
- **No Explicit Point-Validation Failure**: Because both the curve and its
  quadratic twist are twist-secure, X25519/X448 do not require checking whether
  a peer's `u`-coordinate lies on the main curve vs its twist.

## 3. Low-Order Points & the All-Zero Output Check (`B113`)

- **Contributory Behavior (RFC 7748 Section 6.1)**: Because clamping multiplies
  by the cofactor, any peer public key belonging to the small-order subgroup
  (such as the all-zero 32-byte point) maps to the **all-zero** shared output
  regardless of the local private scalar.
- **Mandatory Constant-Time Rejection**: Protocols requiring contributory key
  agreement (such as TLS 1.3, Noise, and WireGuard) MUST check whether the
  X25519/X448 output is all-zero in **constant time** and abort the handshake
  if so. Modern standard libraries (e.g., Go `crypto/ecdh`) perform this check
  automatically and return an error on low-order inputs.

## 4. Key Separation & KDF Hygiene (`B114`)

- **Never Use Raw Output as a Symmetric Key**: The raw X25519/X448 output is a
  curve `u`-coordinate, not uniformly random bytes; ALWAYS pass it through a
  KDF such as HKDF (RFC 5869) bound to a protocol context label and transcript
  hash.
- **Separate Key Agreement from Signing**: X25519 is strictly for key
  agreement; do not reuse an Ed25519 (RFC 8032) signing key pair as an X25519
  DH key pair across protocols without formal domain-separated proofs.
- **Authentication Required**: Plain X25519 provides confidentiality against
  passive eavesdroppers (and forward secrecy with ephemeral keys) but zero
  peer authentication without signatures, certificates, or Noise-style static
  key binding.

## 5. Primary References

- IRTF RFC 7748 -- Elliptic Curves for Security (January 2016):
  https://www.rfc-editor.org/info/rfc7748/
- IETF RFC 8032 -- Edwards-Curve Digital Signature Algorithm (EdDSA):
  https://www.rfc-editor.org/info/rfc8032/
