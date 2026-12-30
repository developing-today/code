# RFC 9851: TLS 1.2 is in Feature Freeze

- **Document**: [RFC 9851](https://www.rfc-editor.org/info/rfc9851/)
- **Status**: Proposed Standard (July 2026)
- **Stream / Area / WG**: IETF / Security Area (SEC) / Transport Layer Security (TLS)
- **Authors**: R. Salz, N. Aviram
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Policy and Scope (Section 1)

RFC 9851 formally places **TLS 1.2** (RFC 5246) into **feature freeze**. No new changes, extensions, cipher suites, supported groups, or features will be approved for TLS 1.2 outside of:

1. **Urgent security fixes** (as determined by TLS Working Group consensus).
2. **New TLS Application-Layer Protocol Negotiation (ALPN) Protocol IDs**.
3. **New TLS Exporter Labels**.

- **TLS-Only Scope**: This freeze applies strictly to **TLS** and explicitly does **not** apply to **DTLS** (in any DTLS version).

## 2. Post-Quantum Cryptography (PQC) Implications (Section 2)

- Following NIST standardization of `ML-KEM` (FIPS 203), `ML-DSA` (FIPS 204), and `SLH-DSA` (FIPS 205), IETF TLS Working Group standardization for PQC and hybrid key exchange is focused exclusively on **TLS 1.3 (RFC 9846) or later**.
- **PQC for TLS 1.2 will never be specified**: Deployments requiring post-quantum security or hybrid key agreement must migrate to TLS 1.3 or later.

## 3. IANA Registry Constraints (Section 4)

No TLS IANA registries are closed, but IANA and TLS Designated Experts are instructed to restrict new TLS entries to TLS 1.3 or later (with an informal `"For TLS 1.3 or later"` indication in the `Comment` column, making no equivalent restriction on DTLS).

### 3.1 Exempt Registries (No New Limitations)

- `TLS Application-Layer Protocol Negotiation (ALPN) Protocol IDs`
- `TLS Exporter Labels`

### 3.2 Frozen-for-TLS-1.2 Registries (23 Registries Updated with the Note)

- `TLS Alerts`
- `TLS Authorization Data Formats`
- `TLS CachedInformationType Values`
- `TLS Certificate Compression Algorithm IDs`
- `TLS Certificate Status Types`
- `TLS Certificate Types`
- `TLS Cipher Suites`
- `TLS ClientCertificateType Identifiers`
- `TLS ContentType`
- `TLS EC Curve Types`
- `TLS EC Point Formats`
- `TLS ExtensionType Values`
- `TLS HandshakeType`
- `TLS HashAlgorithm`
- `TLS Heartbeat Message Types`
- `TLS Heartbeat Modes`
- `TLS KDF Identifiers`
- `TLS PskKeyExchangeMode`
- `TLS SignatureAlgorithm`
- `TLS SignatureScheme`
- `TLS Supplemental Data Formats (SupplementalDataType)`
- `TLS Supported Groups`
- `TLS UserMappingType Values`

Any TLS registry created after RFC 9851 approval must specify whether this TLS 1.3-or-later constraint applies.

## 4. Implementation & Operational Guidance

- Treat TLS 1.2 support as maintenance-only for backward compatibility; do not invest in custom TLS 1.2 extensions or non-standard PQC backports.
- Plan cryptographic modernization (especially PQC hybrid key exchange and ECH per RFC 9849) on TLS 1.3+.
