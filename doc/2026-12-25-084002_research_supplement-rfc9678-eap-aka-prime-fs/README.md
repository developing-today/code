# Research Supplement: IETF RFC 9678 -- Forward Secrecy Extension to EAP-AKA' (EAP-AKA' FS)

- **Batch / Track / Cells**: `21513-b671` / Track H / `H886-H888`
- **Primary Source**: IETF RFC 9678, _Forward Secrecy Extension to the Improved Extensible Authentication Protocol Method for Authentication and Key Agreement (EAP-AKA' FS)_ (https://www.rfc-editor.org/info/rfc9678/)
- **Metadata**: Proposed Standard | March 2025 | Authors: J. Arkko, K. Norrman, J. Preuss Mattsson (Ericsson) | WG: EAP Method Update (EMU), Security Area | DOI: `10.17487/RFC9678` | Updates: RFC 5448, RFC 9048
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9678 defines an optional ephemeral Elliptic Curve Diffie-Hellman (ECDHE) extension to EAP-AKA' (RFC 9048 and RFC 5448), designated **EAP-AKA' FS**. When negotiated, it provides Forward Secrecy (FS) for exported session keys (`MSK`, `EMSK`) and re-authentication keys (`K_re`) without modifying USIM cards, subscriber credentials, intermediate 3GPP network functions, or the number of protocol round trips. It mitigates passive pervasive monitoring (RFC 7258) and prevents retroactive decryption of recorded 5G/cellular traffic if long-term USIM keys are compromised.

## 2. Protocol Architecture and Wire Attributes

### 2.1 Backwards-Compatible Extension Model

- Deployed strictly at the EAP endpoints (mobile terminal / Peer and home network EAP Server); the USIM-to-terminal interface and 3GPP Authentication Database (AD) remain unchanged.
- Uses two new skippable attributes in the `EAP-AKA and EAP-SIM Parameters` space (128-255) carried in `EAP-Request/AKA'-Challenge` and `EAP-Response/AKA'-Challenge`:
  - **`AT_PUB_ECDHE` (Type 152)**: Carries the sender's fresh ephemeral ECDHE public key (32 bytes for X25519 per RFC 7748 Section 5; 33 bytes compressed point for NIST P-256 per SEC 1 Section 2.3.3, zero-padded to a 4-byte multiple).
  - **`AT_KDF_FS` (Type 153, Length = 1)**: Enumerated preference-ordered list of FS KDF + ECDHE group identifiers offered by the Server. The Server includes only one `AT_PUB_ECDHE` matching its first (most preferred) `AT_KDF_FS`.

### 2.2 Mandatory ECDHE Groups and IANA `AT_KDF_FS` Registry

| `AT_KDF_FS` Value | Description                    | Group / Wire Encoding                                       | Implementation Requirement |
| ----------------- | ------------------------------ | ----------------------------------------------------------- | -------------------------- |
| `0`               | Reserved                       | N/A                                                         | Reserved                   |
| `1`               | EAP-AKA' with ECDHE and X25519 | Curve25519 (RFC 7748), 32-byte key                          | REQUIRED                   |
| `2`               | EAP-AKA' with ECDHE and P-256  | NIST P-256 / secp256r1 (SP 800-186), 33-byte compressed key | REQUIRED                   |
| `3-65535`         | Unassigned                     | Specification Required (RFC 8126)                           | Future extension           |

Both curves align with 3GPP TS 33.501 Appendix C.3.4 SUCI encryption profiles.

## 3. Key Derivation Hierarchy (Section 6.3)

RFC 9678 specifies combinations where `AT_KDF = 1` and `AT_KDF_FS` is `1` or `2`:

```text
MK       = PRF'(IK' | CK', "EAP-AKA'" | Identity)
MK_ECDHE = PRF'(IK' | CK' | SHARED_SECRET, "EAP-AKA' FS" | Identity)

K_encr = MK[0..127]          (128 bits, unchanged from RFC 9048)
K_aut  = MK[128..383]        (256 bits, unchanged; protects AT_MAC)
K_re   = MK_ECDHE[0..255]    (256 bits, forward-secret re-auth key)
MSK    = MK_ECDHE[256..767]  (512 bits, exported Master Session Key)
EMSK   = MK_ECDHE[768..1279] (512 bits, exported Extended Master Session Key)
```

- Keeping `K_encr` and `K_aut` identical to RFC 9048 ensures `AT_MAC` authenticates the `AT_KDF_FS` and `AT_PUB_ECDHE` attributes against bidding-down attacks while allowing legacy peers to ignore unknown skippable attributes.
- Validation requirements: P-256 requires at least partial public key validation per NIST SP 800-56A; X25519 endpoints MAY perform constant-time zero-shared-secret checks per RFC 7748 Section 6.1.

## 4. Security, DoS, and Post-Quantum Trade-offs (Section 7)

1. **Order of Checks for DoS Resistance**: Peers MUST verify AKA authentication (`AT_RAND`, `AT_AUTN`) before performing ECDHE computations, and Servers MUST verify `AT_RES` before deriving FS keys. Public-key work executes on the phone CPU rather than the low-power USIM.
2. **Ephemeral Erasure and Key Transport**: Endpoints MUST destroy ephemeral private keys and intermediate state on session close; transport of exported `MSK`/`EMSK` to pass-through authenticators must itself be forward-secure.
3. **`AT_ENCR` Limitation**: Because `K_encr` is derived prior to `SHARED_SECRET`, encrypted data inside `AT_ENCR` (such as re-authentication pseudonyms) is not forward-secret; deployments requiring unlinkability across long-term key compromise should require full EAP-AKA' runs.
4. **Post-Quantum Path**: Symmetric primitives (`CK'`, `IK'`, HMAC-SHA-256) remain quantum-resistant; a future CRQC with the long-term key could break ECC FS, so the protocol's KEM-compatible `AT_PUB_ECDHE` structure leaves room for future PQC KEM allocations in the `AT_KDF_FS` registry.

## 5. References

- RFC 9678: https://www.rfc-editor.org/info/rfc9678/
- RFC 9048 (EAP-AKA'): https://www.rfc-editor.org/info/rfc9048
- RFC 7748 (Elliptic Curves for Security): https://www.rfc-editor.org/info/rfc7748
- RFC 9190 (EAP-TLS 1.3): https://www.rfc-editor.org/info/rfc9190
