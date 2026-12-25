# Research Supplement: IETF RFC 9597 - CBOR Web Token (CWT) Claims in COSE Headers

- **Batch / Track**: `21513-b654` / Track E (`E865-E867`)
- **Primary Source**: IETF RFC 9597, *CBOR Web Token (CWT) Claims in COSE Headers* (Proposed Standard, COSE Working Group, Security Area, T. Looker, M.B. Jones, June 2024, DOI `10.17487/RFC9597`)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9597/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

Section 5.3 of RFC 7519 (JWT) allows selected claims (such as `iss`) to be replicated into JOSE header parameters so recipients can inspect routing or key-discovery metadata even when the token payload is encrypted. CBOR Web Tokens (CWT, RFC 8392) lacked an equivalent mechanism for CBOR Object Signing and Encryption (COSE) structures. Directly placing numeric CWT claim keys into top-level COSE headers is impossible because the numeric namespaces of COSE Header Parameters and CWT Claims collide. RFC 9597 closes this gap by defining a single dedicated COSE Header Parameter that encapsulates a map of CWT claims.

## 2. Normative Specification Summary

### 2.1 Encapsulated CWT Claims Header Parameter

- RFC 9597 registers a single header parameter in the IANA **COSE Header Parameters** registry to hold a CWT Claims Set directly inside a COSE header without colliding with existing COSE header parameter numbers.
- Primary use cases include:
  1. **Encrypted COSE objects** (including encrypted CWTs) where claims such as `iss` (issuer) must remain visible for key discovery prior to decryption.
  2. **Detached signatures** where the payload is transmitted out-of-band.
  3. **Non-CWT / Non-CBOR payloads** (for example, signing a raw binary artifact or bitmap image inside `COSE_Sign1` while still attaching structured `iss` or expiration metadata in the COSE header).

### 2.2 Explicit Interpretation and Trust Boundaries

- RFC 9597 intentionally does not dictate application-specific semantics for claims appearing in the COSE payload, the CWT Claims header parameter, or both.
- Processing the CWT Claims header parameter requires unambiguously knowing its intended interpretation. Unless another authenticated mechanism already supplies this context, using the COSE `typ` (type) Header Parameter (RFC 9596) is **RECOMMENDED**.
- **Critical Security Rule (MUST NOT)**: Recipients MUST NOT trust or use information in the CWT Claims header parameter beyond the level of integrity protection and authentication actually afforded to both the CWT Claims header and the metadata used to derive its intended interpretation (for instance, claims in an *unprotected* COSE header bucket are unauthenticated and must only be treated as untrusted hints such as key-lookup selectors).

## 3. Architectural Relevance to `developing-today/code`

1. **Signing Arbitrary Binary Payloads with Structured Metadata**: Carrying CWT claims inside a protected `COSE_Sign1` header lets systems sign opaque blobs (such as media, packages, or snapshots) with standardized issuer/subject/expiry metadata without wrapping the payload in CBOR.
2. **Namespace Isolation**: Nesting CWT claims under a single registered COSE header key avoids registry collisions while keeping CBOR serialization compact.
3. **Explicit Protected vs. Unprotected Separation**: Enforcing the RFC 9597 trust-boundary rule prevents confusion attacks where an attacker tampers with unprotected header claims before verification.

## 4. Verification Checklist for Downstream Implementers

- Verify that security-sensitive CWT claims (such as `iss`, `sub`, `exp`, `nbf`) are placed in the **protected** COSE header bucket when relied upon for authorization decisions.
- Confirm that any claim read from the **unprotected** header bucket is treated strictly as an untrusted hint and re-verified against the authenticated key or payload.
- Pair CWT Claims headers with explicit typing (such as RFC 9596 `typ`) so verifiers unambiguously bind claim semantics to the application profile.
