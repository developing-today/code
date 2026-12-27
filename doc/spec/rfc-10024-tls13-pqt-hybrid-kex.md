# RFC 10024: Post-Quantum Traditional (PQ/T) Hybrid Key Agreement Mechanisms for TLS 1.3

- **Source:** [RFC 10024](https://www.rfc-editor.org/info/rfc10024/)
- **DOI:** `10.17487/RFC10024`
- **Status:** Proposed Standard (IETF Standards Track, TLS WG / SEC Area)
- **Published:** August 2026
- **Authors:** K. Kwiatkowski (PQShield), P. Kampanakis (AWS), B. E. Westerbaan (Cloudflare), D. Stebila (University of Waterloo)
- **Normative Basis:** TLS 1.3 (RFC 9846), Hybrid Key Exchange in TLS 1.3 (RFC 9954), NIST FIPS 203 (ML-KEM), NIST FIPS 186-5 (P-256 / P-384), RFC 7748 (X25519), NIST SP 800-56Cr2, NIST SP 800-135r1, NIST SP 800-227
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview

RFC 10024 applies the TLS 1.3 hybrid key exchange framework (RFC 9954) to the ratified NIST FIPS 203 Module-Lattice-Based Key Encapsulation Mechanism (ML-KEM) combined with traditional Ephemeral Elliptic Curve Diffie-Hellman (ECDHE). It specifies three Post-Quantum Traditional (PQ/T) hybrid supported groups providing security as long as at least one component algorithm remains secure:

- **`X25519MLKEM768` (`0x11EC` / `4588`)**: Combines ML-KEM-768 with X25519 (RFC 7748). Widely deployed practical default; **Recommended = Y**.
- **`SecP256r1MLKEM768` (`0x11EB` / `4587`)**: Combines secp256r1 (NIST P-256) with ML-KEM-768 for deployments requiring FIPS-approved ECDHE alongside ML-KEM; **Recommended = N**.
- **`SecP384r1MLKEM1024` (`0x11ED` / `4589`)**: Combines secp384r1 (NIST P-384) with ML-KEM-1024 for higher security margin FIPS deployments; **Recommended = N**.

## 2. Wire Formats and Byte Lengths (Section 4)

All three groups use fixed-length public keys, ciphertexts, and shared secrets (per RFC 9954 Section 6). Note the **concatenation order exception**: for historical reasons, `X25519MLKEM768` places the ML-KEM component **first** and X25519 **second** (reversing the RFC 9954 Section 3.2 naming convention), whereas `SecP256r1MLKEM768` and `SecP384r1MLKEM1024` place the uncompressed ECDHE point (RFC 9846 Section 4.3.8.2) **first** and ML-KEM **second**.

| Group                | Code Point        | Client `key_exchange`                                                   | Server `key_exchange`                                                   | Shared Secret                                             |
| -------------------- | ----------------- | ----------------------------------------------------------------------- | ----------------------------------------------------------------------- | --------------------------------------------------------- |
| `X25519MLKEM768`     | `4588` (`0x11EC`) | `ML-KEM-768 ek` (1184 B) \|\| `X25519` (32 B) = **1216 B**              | `ML-KEM-768 ct` (1088 B) \|\| `X25519` (32 B) = **1120 B**              | `ML-KEM ss` (32 B) \|\| `X25519 ss` (32 B) = **64 B**     |
| `SecP256r1MLKEM768`  | `4587` (`0x11EB`) | `P-256 uncompressed` (65 B) \|\| `ML-KEM-768 ek` (1184 B) = **1249 B**  | `P-256 uncompressed` (65 B) \|\| `ML-KEM-768 ct` (1088 B) = **1153 B**  | `P-256 x-coord` (32 B) \|\| `ML-KEM ss` (32 B) = **64 B** |
| `SecP384r1MLKEM1024` | `4589` (`0x11ED`) | `P-384 uncompressed` (97 B) \|\| `ML-KEM-1024 ek` (1568 B) = **1665 B** | `P-384 uncompressed` (97 B) \|\| `ML-KEM-1024 ct` (1568 B) = **1665 B** | `P-384 x-coord` (48 B) \|\| `ML-KEM ss` (32 B) = **80 B** |

### 2.1 Mandatory Validation and Alert Rules (Sections 4.2-4.3)

1. **Server ML-KEM Encapsulation Key Check:** For all three groups, the server **MUST** perform the encapsulation key check from NIST FIPS 203 Section 7.2 on the client's encapsulation key and abort with an `illegal_parameter` alert on failure.
2. **Client ML-KEM Ciphertext Check:** For all three groups, the client **MUST** verify that the ciphertext length matches the negotiated group and abort with an `illegal_parameter` alert if mismatched. If ML-KEM decapsulation fails for any other reason, the client **MUST** abort with an `internal_error` alert.
3. **ECDHE Point Validation:** Both client and server **MUST** process and validate the ECDHE share per RFC 9846 Section 4.3.8.2 and abort with `illegal_parameter` on failure.
4. **ECDHE Shared Secret Calculation:** Both peers **MUST** compute the ECDHE shared secret per RFC 9846 Section 7.4.2 (x-coordinate octet string for P-256/P-384; including the **all-zero shared secret check** for X25519) and abort with `illegal_parameter` on failure.

## 3. Regulatory Context (Section 5)

- **FIPS Compliance (NIST SP 800-56Cr2 / SP 800-135r1):** NIST SP 800-56Cr2 approves HKDF (RFC 5869) over two concatenated shared secrets provided the **first** secret comes from a FIPS-approved, certified key-establishment scheme:
  - In `SecP256r1MLKEM768` and `SecP384r1MLKEM1024`, ECDHE is placed first, so a certified ECDHE implementation satisfies FIPS derivation even if ML-KEM is uncertified.
  - In `X25519MLKEM768`, ML-KEM-768 is placed first, so the ML-KEM implementation must be FIPS-certified for FIPS-approved derivation.
- **NIST SP 800-227 Alignment:** Shared-secret concatenation fed into TLS 1.3 HKDF aligns with composite-KEM and key-combiner guidance in NIST SP 800-227 Sections 4.6.1-4.6.3.

## 4. Security Considerations (Section 6)

- **Transcript Dependency:** Security relies on the TLS 1.3 handshake transcript (RFC 9954); this concatenation combiner cannot be assumed secure outside TLS 1.3.
- **Side-Channel Resistance:** Implementations should resist remote side-channel attacks per NIST SP 800-227.
- **RNG Exposure via ML-KEM Encapsulation Randomness:** During ML-KEM encapsulation (FIPS 203 Algorithms 17 and 20), randomness `m` is encrypted and recovered verbatim by the client during decapsulation (Algorithm 18). An insecure RNG could therefore leak internal state to an active attacker (analogous to Dual_EC attacks in TLS). Implementations should follow FIPS 203 RBG guidance and RFC 9846 Appendix C.1 (and optionally RFC 8937 for cross-session randomness hardening). Sharing an insecure RNG across both ML-KEM and ECDHE compromises both halves.

## 5. IANA Considerations (Section 7)

Registered in the **TLS Supported Groups** registry (per RFC 9847 Section 6):

| Value             | Description          | DTLS-OK | Recommended | Reference |
| ----------------- | -------------------- | ------- | ----------- | --------- |
| `4587` (`0x11EB`) | `SecP256r1MLKEM768`  | Y       | N           | RFC 10024 |
| `4588` (`0x11EC`) | `X25519MLKEM768`     | Y       | Y           | RFC 10024 |
| `4589` (`0x11ED`) | `SecP384r1MLKEM1024` | Y       | N           | RFC 10024 |

### 5.1 Obsoleted Pre-Standard Code Points (Section 7.4)

RFC 10024 obsoletes the experimental Kyber768 draft code points:

- `X25519Kyber768Draft00` (`25497`) -> `Recommended = D`, Comment updated to `"Pre-standards version of Kyber768. Obsoleted by RFC 10024."`
- `SecP256r1Kyber768Draft00` (`25498`) -> `Recommended = D`, Comment updated to `"Pre-standards version of Kyber768. Obsoleted by RFC 10024."`

## 6. Implementation Checklist

1. Enforce exact component ordering: ML-KEM-first for `X25519MLKEM768`, ECDHE-first for `SecP256r1MLKEM768` and `SecP384r1MLKEM1024`.
2. Run FIPS 203 Section 7.2 encapsulation key checks on the server (`illegal_parameter` on failure) and exact ciphertext length checks on the client (`illegal_parameter` on mismatch, `internal_error` on other decapsulation failure).
3. Enforce RFC 9846 Section 4.3.8.2 point validation and Section 7.4.2 all-zero X25519 shared-secret rejection (`illegal_parameter`).
4. Use a cryptographically secure, FIPS 203 / RFC 9846 Appendix C.1 compliant RNG for both ML-KEM `m` and ECDHE scalars.
5. Deprecate and remove `X25519Kyber768Draft00` (`25497`) and `SecP256r1Kyber768Draft00` (`25498`) in favor of `0x11EC`/`0x11EB`/`0x11ED`.
