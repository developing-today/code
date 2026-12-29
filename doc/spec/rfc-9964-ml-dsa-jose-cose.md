# RFC 9964: ML-DSA for JSON Object Signing and Encryption (JOSE) and CBOR Object Signing and Encryption (COSE)

- **RFC:** [RFC 9964](https://www.rfc-editor.org/info/rfc9964/)
- **DOI:** `10.17487/RFC9964`
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** COSE WG / Security Area (SEC)
- **Published:** May 2026
- **Authors:** M. Prorock (Tradeverifyd), O. Steele (Tradeverifyd)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Overview

RFC 9964 specifies JSON Object Signing and Encryption (JOSE) and CBOR Object Signing and Encryption (COSE) serializations, key representations, and thumbprint calculations for the NIST FIPS 204 Module-Lattice-Based Digital Signature Algorithm (**ML-DSA**), covering the three standardized parameter sets: `ML-DSA-44`, `ML-DSA-65`, and `ML-DSA-87`.

To avoid per-algorithm key-type proliferation across post-quantum and future cryptographic algorithms, RFC 9964 introduces the generic **Algorithm Key Pair (`AKP`)** key type for both JWK (RFC 7517) and COSE Key (RFC 9052).

## 2. Algorithm Key Pair (`AKP`) Key Type (Section 3)

The `AKP` key type models an asymmetric key pair bound to a single explicit algorithm identifier:

- **`alg` (REQUIRED):** Identifies the specific algorithm (e.g., `ML-DSA-44`, `ML-DSA-65`, `ML-DSA-87` in JOSE; `-48`, `-49`, `-50` in COSE).
- **`pub` (REQUIRED, Public information class):** Encodes the public key. In JWK, `pub` is base64url-encoded without padding; in COSE Key, `pub` (label `-1`) is a raw CBOR byte string (`bstr`).
- **`priv` (OPTIONAL, Private information class):** Encodes the private key material. MUST NOT appear in public key representations. In JWK, `priv` is base64url-encoded without padding; in COSE Key, `priv` (label `-2`) is a raw CBOR byte string (`bstr`).

## 3. Seed-Only Private Key Representation (Section 4)

Unlike RFC 9881 (which permits seed, expanded key, or both), RFC 9964 mandates a **seed-only** private key format for JOSE and COSE interoperability:

- The `priv` parameter **MUST** be the 32-byte (256-bit) seed value only.
- The expanded private key format is intentionally omitted so implementations share a single compact, canonical representation.
- Implementations derive the expanded private key deterministically from the 32-byte seed using FIPS 204 `KeyGen_internal`.

## 4. Parameter Sets, Sizes, and Invocation Rules (Section 5, Section 7.2)

| Algorithm   | COSE `alg` | JOSE `alg`  | Seed (bytes) | Expanded Private (bytes) | Public Key `pub` (bytes) | Signature (bytes) |
| :---------- | :--------: | :---------- | :----------: | :----------------------: | :----------------------: | :---------------: |
| `ML-DSA-44` |   `-48`    | `ML-DSA-44` |     `32`     |          `2560`          |          `1312`          |      `2420`       |
| `ML-DSA-65` |   `-49`    | `ML-DSA-65` |     `32`     |          `4032`          |          `1952`          |      `3309`       |
| `ML-DSA-87` |   `-50`    | `ML-DSA-87` |     `32`     |          `4896`          |          `2592`          |      `4627`       |

Normative constraints:

1. **Empty context string:** The FIPS 204 `ctx` parameter **MUST** be the empty byte string (`""`) for all three algorithms (`ML-DSA-44`, `ML-DSA-65`, `ML-DSA-87`).
2. **No HashML-DSA:** Pre-hashed `HashML-DSA` variants are explicitly **NOT supported** (Section 7.2).

## 5. AKP Key Thumbprints (Section 6)

- **COSE Key Thumbprint (RFC 9679):** Computed over the deterministic CBOR map containing exactly three entries:
  - `1` (`kty`): `7` (`AKP`)
  - `3` (`alg`): integer algorithm identifier (`-48`, `-49`, or `-50`)
  - `-1` (`pub`): raw `bstr` public key
- **JWK Thumbprint (RFC 7638):** Computed over the canonical UTF-8 JSON object with members in strict lexicographic order: `"alg"`, `"kty"`, `"pub"`.

## 6. IANA Registrations (Section 8)

- **COSE Algorithms (`Recommended: Yes`, Capabilities: `[kty]`):**
  - `ML-DSA-44` = `-48`
  - `ML-DSA-65` = `-49`
  - `ML-DSA-87` = `-50`
- **COSE Key Types:** `AKP` = `7`
- **COSE Key Type Parameters (Key Type `7`):**
  - `pub` = `-1` (`bstr`)
  - `priv` = `-2` (`bstr`)
- **JSON Web Signature and Encryption Algorithms (`Optional`, usage: `alg`):** `ML-DSA-44`, `ML-DSA-65`, `ML-DSA-87`
- **JSON Web Key Types (`Optional`):** `AKP`
- **JSON Web Key Parameters (`kty: AKP`):** `pub` (Public), `priv` (Private)

## 7. Security Considerations (Section 7)

- The 32-byte seed in `priv` MUST receive the same confidentiality and lifecycle protection as an expanded ML-DSA private key.
- Implementations MUST validate that `priv` is exactly 32 bytes before calling `KeyGen_internal`.
- Implementations MUST validate public key encodings via `pkEncode`/`pkDecode` and restrict `skEncode`/`skDecode` to trusted internal sources.
- When both `pub` and `priv` are present in an `AKP` key object, implementations SHOULD verify that the public key derived from the seed matches `pub` to detect mismatched or corrupted key material.

## 8. Conformance Checklist

- [ ] Reject any `AKP` key missing `alg` or `pub`.
- [ ] Reject any `ML-DSA-*` `priv` value whose decoded length is not 32 bytes.
- [ ] Enforce empty `ctx` (`b""`) and reject HashML-DSA invocation attempts.
- [ ] Serialize COSE `AKP` thumbprints with keys `{1: 7, 3: alg, -1: pub}` and JWK thumbprints with `{"alg": ..., "kty": "AKP", "pub": ...}`.
- [ ] Verify public key length (`1312`, `1952`, or `2592`) and signature length (`2420`, `3309`, or `4627`) per algorithm.
