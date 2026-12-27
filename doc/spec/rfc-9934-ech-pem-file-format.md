# RFC 9934: Privacy-Enhanced Mail (PEM) File Format for Encrypted ClientHello (ECH)

- **RFC:** 9934
- **Title:** Privacy-Enhanced Mail (PEM) File Format for Encrypted ClientHello (ECH)
- **Status:** Proposed Standard (IETF Standards Track; Individual Submission in SEC Area)
- **Published:** March 2026
- **Author:** S. Farrell (Trinity College Dublin)
- **DOI:** `10.17487/RFC9934`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9934/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope & Purpose

Encrypted ClientHello (ECH, RFC 9849) for TLS 1.3 (RFC 8446) protects Server Name Indication (SNI) and other ClientHello fields by publishing an `ECHConfigList` structure in DNS HTTPS or SVCB Resource Records (RFC 9460, RFC 9848). Because TLS servers are built on heterogeneous TLS libraries and rotate ECH key pairs periodically, RFC 9934 defines an interoperable PEM file format (extending RFC 7468 conventions) for storing ECH key pairs and `ECHConfigList` configurations.

## 2. ECHConfig PEM File Structure (Section 3)

A compliant PEM ECH file contains **zero or one** private key followed by **one** encoded `ECHConfigList`:

1. **Optional Private Key Block (`-----BEGIN PRIVATE KEY-----` ... `-----END PRIVATE KEY-----`):**
   - MUST be PEM-encoded per RFC 7468 as a **PKCS #8 `PrivateKey`** (`PrivateKeyInfo`).
   - When present, the accompanying `ECHConfigList` MUST contain at least one `ECHConfig` whose public key matches this private key.
2. **Required Public Configuration Block (`-----BEGIN ECHCONFIG-----` ... `-----END ECHCONFIG-----`):**
   - MUST use the exact PEM label string `"ECHCONFIG"` in the encapsulation boundaries.
   - Body MUST be the Base64 encoding (RFC 4648 Section 4) of a wire-format `ECHConfigList` suitable for publication in a DNS HTTPS RR `ech=` SvcParam (RFC 9848).
   - May contain multiple `ECHConfig` entries (e.g., differing extensions, `public_name` values, or `retry_configs` public keys) ordered in decreasing preference per RFC 9849.
3. **Trailing Data:** Any content appearing after `-----END ECHCONFIG-----` SHOULD be ignored by parsers.

### Example Layout (Section 3, Figure 1)

```text
-----BEGIN PRIVATE KEY-----
<Base64-encoded PKCS #8 PrivateKeyInfo>
-----END PRIVATE KEY-----
-----BEGIN ECHCONFIG-----
<Base64-encoded ECHConfigList wire bytes>
-----END ECHCONFIG-----
```

## 3. Operational & Multi-File Usage (Section 3)

- TLS servers may load multiple ECH PEM files simultaneously -- for example, to retain older key pairs for decryption during rotation while selecting only a subset of `ECHConfigList` values to advertise as `retry_configs` during ECH fallback.
- The `ECHCONFIG` Base64 payload maps directly to the `ech=` parameter returned by DNS HTTPS RR queries (e.g., `dig +short HTTPS foo.example.com`).

## 4. Security & IANA Considerations (Sections 4-5)

- **Filesystem Protection:** ECH PEM files containing private keys MUST be protected with the same filesystem permissions and secret-handling controls used for a server's HTTPS certificate private key.
- **DNS Publication Boundary:** Only the `ECHConfigList` (public configuration) may be published in DNS; the private key from an ECH PEM file MUST NOT be published in DNS.
- **DNS Retrieval:** Security considerations of RFC 9848 apply when retrieving `ECHConfigList` values from DNS.
- **IANA Considerations:** This document has no IANA actions.

## 5. Conformance Checklist

- [ ] Accept zero or one `PRIVATE KEY` (PKCS #8, RFC 7468) block preceding exactly one `ECHCONFIG` block.
- [ ] Validate that `"ECHCONFIG"` is the exact PEM encapsulation label and decode its Base64 body per RFC 4648 Section 4 as an `ECHConfigList`.
- [ ] When a private key is present, verify that it corresponds to at least one `ECHConfig` public key in the `ECHConfigList`.
- [ ] Ignore any trailing text after `-----END ECHCONFIG-----`.
- [ ] Never publish or export the `PRIVATE KEY` block into DNS HTTPS/SVCB records.
