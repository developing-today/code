# Research Supplement: RFC 8996 (BCP 195) -- Deprecating TLS 1.0 and TLS 1.1

- **Batch**: `21513-b169` (`code-producer-seat`)
- **Track / Cells**: Track B (`B223`-`B225`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 8996: Deprecating TLS 1.0 and TLS 1.1 (BCP 195, March 2021; K. Moriarty & S. Farrell)](https://www.rfc-editor.org/info/rfc8996/), covering the Historic status transition for TLS 1.0, TLS 1.1, and DTLS 1.0, mandatory handshake version-floor rules, record-layer interoperability nuances, and the cryptographic defects motivating deprecation.

## 2. Formal Standards Status & Document Updates (`B223`)

- **Moved to Historic**: RFC 8996 formally reclassifies TLS 1.0 (RFC 2246), TLS 1.1 (RFC 4346), and DTLS 1.0 (RFC 4347) as Historic.
- **Normative upgrades**: Updates RFC 7525 Sections 3.1.1 and 3.1.2 from `SHOULD NOT` to `MUST NOT` for TLS 1.0 and TLS 1.1 negotiation, obsoletes RFC 7507 (`TLS_FALLBACK_SCSV`, rendered unnecessary once legacy version fallback is prohibited), and updates mandatory minimum protocol references across prior IETF RFCs to TLS 1.2 / DTLS 1.2.

## 3. Handshake Version Floor & Record-Layer Interop (`B224`)

- **Handshake prohibition**: Clients `MUST NOT` send `ClientHello.client_version = {03,02}` (TLS 1.1) or `{03,01}` (TLS 1.0), and servers `MUST NOT` select or send `ServerHello.server_version = {03,02}` or `{03,01}`. Neither clients nor servers may fall back to TLS 1.0, TLS 1.1, or DTLS 1.0.
- **Record-layer interoperability nuance**: While refusing to negotiate TLS 1.0/1.1 at the handshake layer, servers `MUST` continue to accept `{03,XX}` in the outer `TLSPlaintext.version` record-layer field of an initial `ClientHello` for interoperability (including TLS 1.3 clients sending legacy `{03,01}` in `TLSPlaintext.version`), rejecting the handshake only if no acceptable version (>= TLS 1.2) is offered.

## 4. Technical Rationale for Deprecation (`B225`)

- **Lack of AEAD & weak mandatory suites**: Neither TLS 1.0 nor TLS 1.1 supports Authenticated Encryption with Associated Data (AEAD) cipher suites; both rely on MAC-then-Encrypt CBC constructions and include weak mandatory-to-implement suites such as `TLS_DHE_DSS_WITH_3DES_EDE_CBC_SHA`.
- **CBC IV & hash agility defects**: TLS 1.0 lacks explicit per-record initialization vectors (IVs) for CBC mode (exposing it to chosen-plaintext attacks), and neither TLS 1.0 nor TLS 1.1 allows negotiating hash algorithms stronger than SHA-1 in `ServerKeyExchange` and `CertificateVerify` signatures.

## 5. Actionable Engineering Takeaways

1. **Enforce TLS 1.2 as the hard minimum floor across all clients, servers, and ingress proxies**: Disable TLS 1.0/1.1 and DTLS 1.0 unconditionally rather than relying on `TLS_FALLBACK_SCSV`.
2. **Do not reject `TLSPlaintext.version = {03,01}` on the initial `ClientHello` record**: Legacy record-layer version bytes are required for TLS 1.2/1.3 middlebox compatibility; enforce the floor on `ClientHello.client_version` and the `supported_versions` extension instead.
3. **Prefer TLS 1.3 or TLS 1.2 with AEAD cipher suites**: Eliminates CBC padding-oracle and SHA-1 handshake signature exposure completely.

## 6. References

- [RFC 8996: Deprecating TLS 1.0 and TLS 1.1 (BCP 195, IETF RFC Editor)](https://www.rfc-editor.org/info/rfc8996/)
