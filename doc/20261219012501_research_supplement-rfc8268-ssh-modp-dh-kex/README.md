# Research Supplement: RFC 8268 More MODP DH KEX Groups for SSH (B493-B495)

- **Batch**: `21513-b372` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Baushke, _More Modular Exponentiation (MODP) Diffie-Hellman (DH) Key Exchange (KEX) Groups for Secure Shell (SSH)_, RFC 8268 (Standards Track, December 2017; updates RFC 4250 and RFC 4253), https://www.rfc-editor.org/info/rfc8268/

## 1. Motivation and RFC Updates

Produced by the IETF CURDLE working group, RFC 8268 updates RFC 4250 (SSH Assigned Numbers) and RFC 4253 (SSH Transport Layer Protocol) to modernize finite-field Diffie-Hellman key exchange in SSH:

- **Stronger MODP Groups**: Adopts larger Modular Exponentiation (MODP) Diffie-Hellman groups defined in RFC 3526 paired with SHA-2 hashes, superseding weak 1024-bit SHA-1 groups in legacy SSH deployments.
- **Pre-Computation Mitigation**: Fixed Diffie-Hellman prime groups are high-value targets for nation-state or large-scale pre-computation attacks (such as Logjam-class discrete log pre-computation). Moving to larger MODP primes (or generating additional prime sets / elliptic-curve KEX) mitigates this exposure.

## 2. Normative Fix to Peer DH Public Key Validation (Section 4)

RFC 4253 Section 8 point 3 contained an off-by-one boundary error when specifying the valid range for client public key `e` and server public key `f`:

| Specification                  | Peer Public Key Rule                                     | Security Consequence                                                                                                                         |
| ------------------------------ | -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| RFC 4253 Section 8 (erroneous) | Closed interval `[1, p - 1]`                             | Permitted `e = 1` or `e = p - 1`, allowing a malicious peer to force the shared secret into the trivial two-element subgroup `{1, p - 1}`.   |
| RFC 8268 Section 4 (amended)   | Strict open interval `1 < e < p - 1` and `1 < f < p - 1` | Excludes both endpoints; values outside these bounds MUST NOT be sent or accepted, and any violation MUST fail the key exchange immediately. |

## 3. Implementation Takeaways for SSH and Cryptographic Protocol Engines

1. **Enforce strict open-interval bounds (`1 < pubkey < p - 1`)** in every finite-field DH implementation, never trusting legacy `[1, p - 1]` text from RFC 4253.
2. **Prefer modern elliptic-curve KEX (e.g., Curve25519 / RFC 8731) ahead of MODP**, keeping RFC 8268 SHA-2 MODP groups strictly as fallback interoperability options and disabling 1024-bit SHA-1 groups.
3. **Fail closed on malformed peer keys**: a single out-of-range `e` or `f` must terminate the SSH KEX handshake rather than falling back or clamping.

- **Primary Source**: M. Baushke, _More Modular Exponentiation (MODP) Diffie-Hellman (DH) Key Exchange (KEX) Groups for Secure Shell (SSH)_, RFC 8268 (Standards Track, December 2017; updates RFC 4250 and RFC 4253), https://www.rfc-editor.org/info/rfc8268/
  | Specification | Peer Public Key Rule | Security Consequence |
  | --- | --- | --- |
  | RFC 4253 Section 8 (erroneous) | Closed interval `[1, p - 1]` | Permitted `e = 1` or `e = p - 1`, allowing a malicious peer to force the shared secret into the trivial two-element subgroup `{1, p - 1}`. |
  | RFC 8268 Section 4 (amended) | Strict open interval `1 < e < p - 1` and `1 < f < p - 1` | Excludes both endpoints; values outside these bounds MUST NOT be sent or accepted, and any violation MUST fail the key exchange immediately. |
