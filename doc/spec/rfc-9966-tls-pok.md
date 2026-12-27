# RFC 9966: Bootstrapped TLS Authentication with Proof of Knowledge

- **RFC:** [RFC 9966](https://www.rfc-editor.org/info/rfc9966/)
- **DOI:** `10.17487/RFC9966`
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** EMU WG / Security Area (SEC)
- **Published:** May 2026
- **Authors:** O. Friel (Cisco), D. Harkins (HPE)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Overview

RFC 9966 specifies **TLS-POK (TLS Proof of Knowledge)**, a TLS 1.3 mutual authentication mechanism for zero-touch device onboarding when the network registrar already possesses the device's out-of-band **Bootstrap Key (BSK)** public key (for example, scanned from a Wi-Fi Alliance Device Provisioning Protocol (DPP) QR code or Bill of Materials).

TLS-POK targets wired IEEE 802.1X Ethernet onboarding and **SHOULD NOT** be used for wireless discovery (where Wi-Fi Easy Connect / DPP handles discovery). Because of QR code payload size constraints, TLS-POK supports **ECDSA only** (RSA and post-quantum signature algorithms are unsupported).

## 2. Bootstrap Key (BSK) Requirements (Section 2)

- **Key Generation:** EC key pair suitable for ECDSA, generated and validated per NIST FIPS 186-5 Section 6.2. Devices SHOULD have a unique BSK per manufactured unit.
- **Wire / Canonical Encoding:** The BSK public key **MUST** be DER-encoded ASN.1 `SEQUENCE SubjectPublicKeyInfo` (RFC 5480), including the `AlgorithmIdentifier`, with `subjectPublicKey` encoded in **compressed point format**.
- **Availability Constraint:** The BSK public key **MUST NOT** be freely broadcast or exposed on the network; possession of the BSK public key by the server serves as the authorization proof during bootstrapping.

## 3. External PSK (EPSK) Derivation (Section 3.1)

TLS-POK imports the BSK public key as a TLS 1.3 External Pre-Shared Key (EPSK) using RFC 9258 (`Importing External Pre-Shared Keys for TLS 1.3`) and RFC 5869 HKDF with **SHA-256** (`L = 32`, NULL salt = 32 zero bytes):

- `Base Key`: Raw DER-encoded `SubjectPublicKeyInfo` bytes. Zero-byte padding **MUST NOT** be added.
- `epskid = HKDF-Expand(HKDF-Extract(<>, Base Key), "tls13-bspsk-identity", 32)`
- `ImportedIdentity` (RFC 9258):
  - `external_identity` = `epskid`
  - `context` = `"tls13-bsk"`
  - `target_protocol` = `TLS1.3 (0x0304)`
  - `target_kdf` = `<RFC 9258 KDF>`

Appendix A provides four normative HKDF test vectors covering `prime256v1`, `secp384r1`, `secp521r1`, and `brainpoolP256r1`.

## 4. TLS 1.3 Handshake Flow (Section 3.2)

TLS-POK combines three TLS 1.3 extensions in a single handshake:

1. **RFC 8773 (`tls_cert_with_extern_psk`):** Binds external PSK authentication with certificate-based authentication.
2. **RFC 9258 (`pre_shared_key`):** Carries the derived `ImportedIdentity` (`epskid`).
3. **RFC 7250 (`client_certificate_type = RawPublicKey`):** Carries the client's BSK public key as a Raw Public Key.

Normative handshake rules:

- **Key Schedule:** MUST combine both the EPSK (`Early Secret`) and an `(EC)DHE` `key_share` (`Handshake Secret`).
- **Deferred Client BSK Disclosure:** The server sends `CertificateRequest`. The client **MUST NOT** transmit its BSK public key in the `Certificate` message until **after** processing `ServerHello` and verifying the server's PSK proof (confirming the server already knows the BSK public key).
- **Proof of Possession:** The server MUST verify that the client's `Certificate` RawPublicKey matches the BSK public key associated with the negotiated EPSK and that the client proves possession of the corresponding BSK private key via an ECDSA `CertificateVerify` signature.
- **Server Certificate Validation:** Under the Resurrecting Duckling onboarding model, the client MAY skip validating the server's certificate chain because the server's knowledge of the BSK public key authenticates the registrar.

## 5. EAP / TEAP Integration and IANA Registration (Sections 4-5)

- **EAP Method Scope:** Currently defined for **TEAP (RFC 9930)** only.
- **Single-Purpose Bootstrap:** The BSK MUST be used only for initial device bootstrap and never reused for subsequent operational EAP authentications.
- **IANA Registration:** Adds the following entry to the RFC 9965 `EAP Provisioning Identifiers` registry:
  - EPI: `tls-pok-dpp@teap.eap.arpa`
  - Method Type: `TEAP`
  - Reference: RFC 9966

## 6. Conformance Checklist

- [ ] Encode BSK public keys as DER `SubjectPublicKeyInfo` with compressed EC point format and zero added padding.
- [ ] Derive `epskid` with HKDF-SHA-256 (`L = 32`, label `"tls13-bspsk-identity"`) and `ImportedIdentity.context = "tls13-bsk"`; verify against Appendix A vectors (`prime256v1`, `secp384r1`, `secp521r1`, `brainpoolP256r1`).
- [ ] Enforce both EPSK and `(EC)DHE` in the TLS 1.3 key schedule (`psk_dhe_ke`).
- [ ] Withhold client `Certificate` until `ServerHello` PSK verification succeeds.
- [ ] Verify exact equality between client `RawPublicKey` and the EPSK-bound BSK public key, plus valid ECDSA `CertificateVerify`.
- [ ] Restrict EAP usage to TEAP with EPI `tls-pok-dpp@teap.eap.arpa` during bootstrap only.
