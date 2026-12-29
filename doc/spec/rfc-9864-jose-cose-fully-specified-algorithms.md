# RFC 9864: Fully-Specified Algorithms for JOSE and COSE

- **Status:** Proposed Standard (October 2025)
- **Authors:** M.B. Jones (Self-Issued Consulting), O. Steele (Tradeverifyd)
- **Working Group / Area:** IETF JOSE WG, Security Area
- **Updates:** RFC 7518, RFC 8037, RFC 9053
- **DOI:** `10.17487/RFC9864`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9864/
- **Program Tracking:** Refs #21513, Refs #18437, Refs #20785 (Track D, D943-D945)

## 1. Purpose and Architectural Scope

RFC 9864 establishes the requirement that algorithm identifiers in JSON Object
Signing and Encryption (JOSE) and CBOR Object Signing and Encryption (COSE)
MUST be _fully-specified_ rather than _polymorphic_.

- **Fully-specified algorithm identifier:** Unambiguously determines all
  cryptographic parameters (elliptic curve, hash function, signature/encryption
  scheme) from the algorithm identifier(s) alone, without inspecting key
  material or key parameters (such as `crv`).
- **Polymorphic algorithm identifier:** Leaves one or more cryptographic
  parameters underspecified, forcing implementations to infer them from keys
  or external context (for example, JOSE `EdDSA` or COSE `ES256`, `ES384`,
  `ES512`, `EdDSA`).

Polymorphic identifiers complicate algorithm negotiation, static policy
enforcement, and cryptographic agility, and create interoperability and
security hazards when keys and algorithms are decoupled.

## 2. Fully-Specified Digital Signature Algorithms

### 2.1 COSE Fully-Specified ECDSA Algorithms (Section 2.1, Table 1)

RFC 9864 registers seven fully-specified ECDSA algorithm identifiers in the
IANA COSE Algorithms registry, pairing each elliptic curve explicitly with its
hash function:

| Name     | Value  | Elliptic Curve      | Hash Function | Recommended |
| -------- | ------ | ------------------- | ------------- | ----------- |
| `ESP256` | `-9`   | P-256 (`secp256r1`) | SHA-256       | Yes         |
| `ESP384` | `-51`  | P-384 (`secp384r1`) | SHA-384       | Yes         |
| `ESP512` | `-52`  | P-521 (`secp521r1`) | SHA-512       | Yes         |
| `ESB256` | `-265` | BrainpoolP256r1     | SHA-256       | No          |
| `ESB320` | `-266` | BrainpoolP320r1     | SHA-384       | No          |
| `ESB384` | `-267` | BrainpoolP384r1     | SHA-384       | No          |
| `ESB512` | `-268` | BrainpoolP512r1     | SHA-512       | No          |

Implementations validating a COSE ECDSA signature with one of these identifiers
MUST verify that the verification key curve matches the curve fixed by the
algorithm identifier and reject mismatches.

### 2.2 JOSE and COSE Fully-Specified EdDSA Algorithms (Section 2.2, Table 2)

RFC 9864 registers explicit EdDSA algorithm identifiers for both JOSE and COSE
referencing RFC 8032:

| Name      | COSE Value | Reference            | JOSE Implementation Requirements | COSE Recommended |
| --------- | ---------- | -------------------- | -------------------------------- | ---------------- |
| `Ed25519` | `-19`      | RFC 8032 Section 5.1 | Optional                         | Yes              |
| `Ed448`   | `-53`      | RFC 8032 Section 5.2 | Optional                         | Yes              |

## 3. Fully-Specified Encryption Algorithms (Section 3)

Encryption in JOSE and COSE uses a pair of algorithm identifiers:

- **JWE (JOSE):** Combines `alg` (key management) and `enc` (content
  encryption). The combination is fully-specified when `alg` and `enc` together
  fix all cryptographic parameters; in JOSE, `alg` MAY derive parameters such
  as `keydatalen` from `enc`.
- **COSE Encryption:** Combines the outer content encryption `alg` in
  `COSE_Encrypt` with the inner key management `alg` in `COSE_recipient`. Both
  identifiers together must fully determine all cryptographic parameters without
  ambiguity from key objects.

## 4. Deprecations, Registry Policy, and Status Values (Section 4)

### 4.1 Deprecated Polymorphic Identifiers (Sections 4.1.2, 4.2.2)

- **JOSE:** `EdDSA` is updated to `Deprecated` (use `Ed25519` or `Ed448`).
- **COSE:** `ES256` (`-7`), `ES384` (`-35`), `ES512` (`-36`), and `EdDSA`
  (`-8`) are updated to `Recommended: Deprecated` (use `ESP256`, `ESP384`,
  `ESP512`, `Ed25519`, or `Ed448`).

### 4.2 Designated Expert Instructions (Section 4.3)

RFC 9864 updates RFC 7518 Section 7.1 (JOSE) and RFC 9053 Section 10.4 (COSE):
Designated Experts MUST only register fully-specified algorithm identifiers and
MUST NOT register new polymorphic algorithm identifiers.

### 4.3 COSE Recommended Enum Completion (Section 4.4)

RFC 9864 defines `Deprecated` alongside `Prohibited` to complete the COSE
Algorithms registry `Recommended` column values:

- `Yes`: Recommended for general use.
- `No`: Not recommended for general use, but permitted where needed.
- `Filter Only`: Reserved for filtering/matching contexts.
- `Deprecated`: A preferred replacement exists and SHOULD be used in new
  deployments; existing deployments may continue during transition.
- `Prohibited`: MUST NOT be used (known broken or unsafe).

## 5. Unchanged Algorithms (Section 6)

RFC 9864 does not update RSA (`RS*`, `PS*`), ECDH key agreement algorithms, or
COSE `HSS-LMS`. Existing registrations for those families remain as specified
in their governing RFCs.

## 6. Security Considerations (Section 7)

1. **Single-algorithm key binding:** A cryptographic key MUST be used with only
   a single algorithm unless formal cryptographic analysis proves multi-algorithm
   reuse safe.
2. **Cross-protocol and key-reuse mitigation in COSE:** Implementations MUST
   apply RFC 9459 mitigations (restricting to AEAD content encryption or binding
   the content encryption algorithm to the key protection algorithm) to prevent
   cross-algorithm attacks.
3. **Strict parameter enforcement:** Verifiers MUST reject signatures or
   ciphertexts where the key's curve or key type conflicts with the
   fully-specified algorithm identifier.

## 7. Implementation Checklist

- [ ] Register and dispatch COSE `ESP256` (`-9`), `ESP384` (`-51`), `ESP512`
      (`-52`), `ESB256` (`-265`), `ESB320` (`-266`), `ESB384` (`-267`), `ESB512`
      (`-268`), `Ed25519` (`-19`), and `Ed448` (`-53`).
- [ ] Support JOSE `Ed25519` and `Ed448` alongside legacy `EdDSA` only where
      backward compatibility is explicitly configured.
- [ ] Enforce curve-to-algorithm equality before cryptographic verification.
- [ ] Emit deprecation warnings or policy blocks for polymorphic identifiers
      in new token/message issuance paths.
