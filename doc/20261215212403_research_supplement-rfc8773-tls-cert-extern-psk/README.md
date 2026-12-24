# RFC 8773: TLS 1.3 Certificate-Based Authentication with an External PSK

- **Batch**: `21513-b223` (`code-producer-seat`, Track B `B295`-`B297`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: R. Housley, IETF RFC 8773 (March 2020, Experimental), _TLS 1.3 Extension for Certificate-Based Authentication with an External Pre-Shared Key_ (`https://www.rfc-editor.org/info/rfc8773/`)

## 1. Problem Statement and Motivation

Standard TLS 1.3 (RFC 8446) treats certificate-based server authentication (`Certificate` + `CertificateVerify`) and Pre-Shared Key (PSK) authentication as mutually exclusive handshake modes. RFC 8773 defines an Experimental TLS 1.3 extension that combines both: the server still authenticates with an X.509 certificate and digital signature, while a high-entropy **external PSK** is mixed into the TLS 1.3 key schedule to provide defense-in-depth against "harvest now, decrypt later" attacks from future cryptanalytically relevant quantum computers targeting Diffie-Hellman / ECDHE key agreement.

## 2. Wire Format (`tls_cert_with_extern_psk`, Type `33`)

RFC 8773 registers `ExtensionType` value `33` (`tls_cert_with_extern_psk`):

- **Allowed messages**: MAY appear only in `ClientHello` and `ServerHello`; MUST NOT appear in any other handshake message.
- **Payload**: Empty in both `ClientHello` and `ServerHello` (acts as a boolean negotiation flag).
- **Required companion extensions**: Always accompanied by `pre_shared_key` (carrying external PSK identities and binders) and `psk_key_exchange_modes` (`psk_dhe_ke`). If certificate-based client authentication is also required, the client sends `Certificate` and `CertificateVerify` per RFC 8446 Sections 4.4.2 and 4.4.3.

## 3. Key Schedule Integration and Hash Binding

- Without this extension, the initial TLS 1.3 key schedule derives its first-stage key via `HKDF-Extract(0, 0)`.
- With `tls_cert_with_extern_psk` negotiated, the external PSK is supplied as input to that extraction step (`HKDF-Extract(External PSK, 0)`), while ephemeral (EC)DHE still contributes to the handshake key derivation and server `Certificate` + `CertificateVerify` messages remain mandatory.
- Per RFC 8446 Section 4.2.11, each external PSK MUST be bound to a single hash algorithm when provisioned, defaulting to **SHA-256**.
- Any entropy contributed by the external PSK strictly strengthens key derivation without weakening standard TLS 1.3 authentication guarantees.

## 4. Privacy and Operational Considerations

- **Plaintext PSK identities**: Because `pre_shared_key` identities are sent in plaintext inside `ClientHello`, passive observers can correlate or track clients that reuse static PSK identities across connections. Deployments should rotate PSK identifiers or restrict usage to controlled peer-to-peer / enterprise links.
- **Interoperability note**: RFC 8773 was published as Experimental and has follow-on standardization work (`draft-ietf-tls-8773bis` / RFC 9973); verify peer support before requiring `tls_cert_with_extern_psk(33)` in strict mode.
- **Primary Source**: R. Housley, IETF RFC 8773 (March 2020, Experimental), *TLS 1.3 Extension for Certificate-Based Authentication with an External Pre-Shared Key* (`https://www.rfc-editor.org/info/rfc8773/`)
