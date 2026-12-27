# RFC 9799 -- ACME Extensions for ".onion" Special-Use Domain Names

- **Batch / Track**: `21513-b697` / Track F (`F922-F924`)
- **Primary Source**: [RFC 9799](https://www.rfc-editor.org/info/rfc9799/) (Q Misell, Ed.; ACME WG; June 2025; Proposed Standard; DOI: `https://doi.org/10.17487/RFC9799`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Identifier Rules and Challenge Compatibility (F922)

RFC 9799 extends ACME (RFC 8555) to issue X.509 certificates for Tor v3 `.onion` special-use domain names (including subdomains; legacy Tor v2 `.onion` addresses MUST NOT be used).

- **Identifier Type**: Reuses the standard ACME `"dns"` identifier type.
- **Existing Challenge Rules**:
  - `dns-01`: MUST NOT be used for `.onion` identifiers (no global DNS hierarchy exists).
  - `http-01` and `tls-alpn-01`: MAY be used. ACME servers SHOULD follow HTTP redirects for `.onion` targets, but MUST NOT route validation requests for non-`.onion` domains over Tor (mitigating Tor exit-node hijacking).
- **Direct Tor Connectivity**: ACME validation servers MUST connect to the Tor network directly and MUST NEVER rely on Tor2Web proxies.

## 2. The `onion-csr-01` Challenge and `.onion` CAA Processing (F923)

RFC 9799 introduces the `onion-csr-01` validation method (supporting wildcard `.onion` certificates aligned with CA/Browser Forum BR Appendix B.2.b):

- **Challenge Object Fields**:
  - `type`: `"onion-csr-01"`.
  - `nonce`: Base64-encoded (with padding) server nonce with at least 64 bits of entropy and a maximum validity of 30 days.
  - `authKey` (optional): Server Ed25519 JWK (RFC 8037), unique per Hidden Service; servers MUST allow at least 30 minutes for Hidden Service descriptor propagation when client authorization is used.
- **Client Response**: Client constructs a PKCS#10 CSR signed with the `.onion` Hidden Service private key (distinct from the certificate key used at order finalization) embedding raw-bytes extensions `caSigningNonce` (OID `2.23.140.41`) and `applicantSigningNonce` (OID `2.23.140.42`, >= 64 bits entropy), and submits the DER bytes as base64url in `csr`. Standard RFC 8555 key authorization is not used.

### CAA Discovery and In-Band `onionCAA`

| Mechanism          | Location / Format                                                                                                                                                   | Normative Behavior                                                              |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Descriptor CAA     | Second Layer Hidden Service Descriptor: `"caa" SP flags SP tag SP value NL`                                                                                         | All subdomains inherit the apex `.onion` CAA set; never query the `.onion` TLD. |
| Critical Marker    | First Layer Hidden Service Descriptor: `"caa-critical" NL`                                                                                                          | Blocks issuance if the CA cannot decrypt the Second Layer descriptor.           |
| In-Band `onionCAA` | Optional dictionary in order finalize request: `caa` (string or null), `expiry` (64-bit Unix int <= 8 hours), `signature` (base64url Ed25519 over UTF-8 `"onion-caa | " \|\| expiry \|\| "                                                            | " \|\| caa`) | Used when descriptor CAA cannot be retrieved directly; directory `meta` exposes boolean `inBandOnionCAARequired` (IANA registers `onionCAARequired` error type & metadata field alongside `onion-csr-01`). |

## 3. Security, Privacy, and Conformance Checklist (F924)

1. **Account Key Isolation**: Operators SHOULD use a separate ACME account key per Hidden Service to prevent correlating distinct `.onion` services.
2. **Certificate Transparency Exposure**: Clients and operators MUST be warned that public CT logs (RFC 9162) disclose `.onion` addresses upon issuance.
3. **Cryptographic Verification**: Strictly enforce Ed25519 signature verification over exact UTF-8 `"onion-caa|"` payloads, reject expired `onionCAA` (> 8h), and enforce distinct `.onion` identity keys vs. order-finalization certificate keys.
