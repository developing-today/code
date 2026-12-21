# Research Supplement: RFC 7250 TLS & DTLS Raw Public Keys -- Extensions, SPKI & Negotiation

- **Batch**: `21513-b156` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B205`-`B207`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 7250: Using Raw Public Keys in Transport Layer Security (TLS) and Datagram Transport Layer Security (DTLS)](https://www.rfc-editor.org/info/rfc7250/) ([full text](https://www.rfc-editor.org/rfc/rfc7250.txt)), covering the `client_certificate_type` and `server_certificate_type` extensions, DER-encoded `SubjectPublicKeyInfo` payloads, server negotiation and failure alerts, and out-of-band key verification.

## 2. Extension Structure and DER `SubjectPublicKeyInfo` Payload (`B205`)

RFC 7250 enables TLS and DTLS endpoints to authenticate with raw public keys instead of full X.509 certificate chains without defining new cipher suites:

- **Two extensions**: `client_certificate_type` and `server_certificate_type` are carried in `ClientHello` (as preference-ordered lists) and echoed in `ServerHello` (as a single selected value) so both peers know unambiguously how to parse the `Certificate` payload.
- **Wire encoding**: When `RawPublicKey` is negotiated, the `Certificate` message payload MUST carry the ASN.1 DER encoding (X.690) of the peer's `SubjectPublicKeyInfo` structure, which includes the algorithm identifier (with any required parameters) and the public key bits.
- **Asymmetric / mixed combinations**: Client and server certificate types are negotiated independently -- for example, a server may present a standard X.509 certificate while authenticating a constrained client via a raw public key.

## 3. Server Negotiation Outcomes and Handshake Integrity (`B206`)

RFC 7250 Section 4 defines three mutually exclusive server outcomes upon receiving `client_certificate_type` / `server_certificate_type` in `ClientHello`:

1. **Extension unsupported**: The server omits the extension from `ServerHello` and proceeds with default X.509 certificate behavior.
2. **Extension supported, no common type**: The server MUST terminate the handshake with a fatal `unsupported_certificate` alert rather than silently falling back.
3. **Extension supported, common type selected**: The server returns a single selected certificate type in `ServerHello` and both peers parse the corresponding `Certificate` payload accordingly.
4. **Tampering detection**: Because `ClientHello` and `ServerHello` extensions are included in the handshake transcript hash, an on-path attacker attempting to strip or alter the negotiated certificate type causes `Finished` verification to fail.

## 4. Out-of-Band Authentication and Constrained Deployments (`B207`)

- **No embedded PKI metadata**: Unlike X.509 certificates, a `SubjectPublicKeyInfo` carries no subject name, issuer chain, validity window, or revocation pointers.
- **Out-of-band binding required**: Whenever `RawPublicKey` is selected for client or server authentication, the peer MUST validate the received `SubjectPublicKeyInfo` via an out-of-band mechanism such as DANE TLSA records (RFC 6698), pre-provisioned allowlists, or SDP key fingerprints.

## 5. Actionable Engineering & Lint Takeaways

1. **Never accept `RawPublicKey` without an explicit out-of-band verifier**: Treating a raw public key as trusted merely because the handshake succeeded provides no peer identity assurance.
2. **Enforce strict single-value parsing in `ServerHello` and fail closed with `unsupported_certificate`**: Reject ambiguous `Certificate` payloads when a peer omits the negotiated type.
3. **Prefer DER-canonical `SubjectPublicKeyInfo` byte comparisons or SHA-256 SPKI pins**: Avoid re-encoding or loose key comparisons when pinning raw keys.

## 6. References

- [RFC 7250: Using Raw Public Keys in TLS and DTLS (RFC Editor Info)](https://www.rfc-editor.org/info/rfc7250/)
- [RFC 7250 Full Text](https://www.rfc-editor.org/rfc/rfc7250.txt)
- [IETF Datatracker: RFC 7250 History](https://datatracker.ietf.org/doc/rfc7250/history/)
