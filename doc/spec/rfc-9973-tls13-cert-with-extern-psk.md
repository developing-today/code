# RFC 9973: TLS 1.3 Extension for Using Certificates with an External Pre-Shared Key

- **Document:** [RFC 9973](https://www.rfc-editor.org/info/rfc9973/)
- **Status:** Proposed Standard (IETF Standards Track; Obsoletes RFC 8773)
- **Working Group / Area:** TLS / Security (SEC)
- **Published:** July 2026
- **DOI:** `10.17487/RFC9973`
- **Author:** R. Housley (Vigil Security)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Security Motivations (Section 3)

RFC 9973 elevates RFC 8773 from Experimental to Proposed Standard and obsoletes
it. It defines a TLS 1.3 (RFC 9846) extension allowing a client and server to
authenticate with certificates (or Raw Public Keys per RFC 7250) while also
mixing an **external Pre-Shared Key (PSK)** into the TLS 1.3 key schedule
alongside `(EC)DHE`.

Two primary deployment motivations are addressed:

1. **Quantum-Resilient Confidentiality:** Mixing a strong external PSK (at least
   128 bits of entropy, paired with a symmetric cipher of at least 128-bit
   security) with `(EC)DHE` protects traffic confidentiality against a future
   Cryptographically Relevant Quantum Computer (CRQC) performing harvest-now,
   decrypt-later attacks. RFC 9973 explicitly notes that an external PSK does
   **not** strengthen certificate or digital signature authentication against a
   CRQC.
2. **Enterprise Device Enrollment:** Enables initial device provisioning using a
   factory-provisioned secret (RFC 9966) combined with certificate-based
   authentication.

## 2. Extension Syntax and Handshake Rules (Sections 4-5)

IANA updates the reference for extension `tls_cert_with_extern_psk(33)` in the
`TLS ExtensionType Values` registry (Section 6).

- **Extension Payload:** Empty (`Empty` struct).
- **Permitted Messages:** Permitted **ONLY** in `ClientHello` and `ServerHello`.
  - MUST NOT appear in any other handshake message.
  - MUST NOT appear in `ServerHello` unless the client offered it in
    `ClientHello`.
  - Any violation MUST cause the receiving peer to abort the handshake with an
    `illegal_parameter` alert.

### 2.1 Mandatory Companion Extensions in `ClientHello`

When a client includes `tls_cert_with_extern_psk(33)` in `ClientHello`, it MUST
also include:

1. `key_share`
2. `supported_groups`
3. `psk_key_exchange_modes` -- MUST include `psk_dhe_ke`; the server MUST select
   `psk_dhe_ke` for the initial handshake.
4. `pre_shared_key` -- MUST be the last extension in `ClientHello` and MUST
   contain **only external PSKs**.

### 2.2 Strict Validation and Alert Conditions

- **No Resumption PSKs or 0-RTT:** If a client offers a resumption PSK or the
  `early_data` extension alongside `tls_cert_with_extern_psk(33)`, the server
  MUST abort the handshake with an `illegal_parameter` alert.
- **PSK Hash Binding & Ticket Age:** Each external PSK has a bound hash
  algorithm established at provisioning time (defaulting to SHA-256). The client
  SHOULD set `obfuscated_ticket_age` to `0`, and servers MUST ignore its value.
- **Binder Validation:** The server MUST validate the `pre_shared_key` binder;
  on failure, the server MUST abort with an `illegal_parameter` alert.
- **Certificate Authentication Enabled:** Negotiating
  `tls_cert_with_extern_psk(33)` lifts the base TLS 1.3 restriction against
  sending `CertificateRequest` when a PSK is used, allowing both server and
  client authentication via X.509 certificates or Raw Public Keys (RFC 7250).

## 3. Key Schedule Derivation

The TLS 1.3 key schedule incorporates the external PSK as the `Early Secret`
input before mixing in the `(EC)DHE` shared secret:

```text
Early Secret     = HKDF-Extract(0, External PSK)
Handshake Secret = HKDF-Extract(Derive-Secret(Early Secret, "derived", ""), (EC)DHE)
Main Secret      = HKDF-Extract(Derive-Secret(Handshake Secret, "derived", ""), 0)
```

This corrects the `HKDF-Extract` argument order from RFC 8773 Erratum 8888
(salt first, IKM second). If the client and server hold mismatched external PSK
values, decryption of the server's encrypted handshake messages fails and the
client aborts with a `decrypt_error` alert.

## 4. Summary of Changes Since RFC 8773 (Appendix A)

- Elevated from Experimental to Proposed Standard (Standards Track).
- Incorporated RFC 8773 Erratum 8888 (`HKDF-Extract` argument order) and
  Erratum 7598 fixes.
- Made `supported_groups` explicitly mandatory in `ClientHello`.
- Separated confidentiality analysis from authentication analysis with respect
  to CRQC threats.
- Documented Encrypted Client Hello (ECH, RFC 9849) as a privacy mitigation for
  plaintext external PSK identities in `ClientHello`.
- Updated terminology to align with current TLS 1.3 conventions (`CRQC`,
  `Main Secret`).

## 5. Verification Checklist for Implementations

- Enforce `illegal_parameter` abort when `tls_cert_with_extern_psk(33)` appears
  outside `ClientHello`/`ServerHello`, in an unsolicited `ServerHello`, with a
  non-empty payload, with a resumption PSK, with `early_data`, or with an
  invalid binder.
- Require `key_share`, `supported_groups`, `psk_key_exchange_modes` containing
  `psk_dhe_ke`, and trailing `pre_shared_key` in `ClientHello`.
- Verify `HKDF-Extract(0, External PSK)` argument order and confirm mismatched
  PSKs yield a client `decrypt_error` alert.
- Confirm server `CertificateRequest` and client certificate / RPK (RFC 7250)
  authentication proceed cleanly when the extension is negotiated.
