# RFC 9261: Exported Authenticators in TLS

- **Track / Cells**: Track B (`B265`, `B266`, `B267`)
- **Batch**: `21513-b201` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Post-Handshake Identity Proofs Over Application-Layer Transports

RFC 9261 defines **Exported Authenticators (EAs)**, a mechanism allowing either peer on an established TLS or DTLS connection to generate a structured, connection-bound proof of certificate possession _after_ the initial handshake and transmit it at the application layer (for example, over HTTP/2 or HTTP/3 frames or secondary channels):

- **Request / Response roles**:
  - **Clients** MUST NOT send an Exported Authenticator without a preceding **Authenticator Request** from the server.
  - **Servers** may generate an authenticator either in response to a client Authenticator Request or spontaneously (choosing their own `certificate_request_context`).
- **Protocol prerequisites**: Works with **TLS 1.3 / DTLS 1.3** (RFC 8446) and **TLS 1.2 / DTLS 1.2** _only_ when the **RFC 7627** extended session-hash extension was negotiated (to prevent key-synchronization attacks). Older TLS/DTLS 1.0 and 1.1 connections are excluded.
- **Handshake completion rule**: To prevent client/server disagreement on authentication state, servers MUST verify the client `Finished` message before generating or accepting an Exported Authenticator.

## 2. Wire Construction and Security Invariants

An Exported Authenticator is the concatenation of three serialized TLS 1.3 handshake messages (including type and length headers):

```text
Certificate || CertificateVerify || Finished
```

1. **Transcript & signature context**: `CertificateVerify` signs `64 * 0x20 || "Exported Authenticator" || 0x00 || Hash(Handshake Context || authenticator request || Certificate)`, cryptographically binding the proof to the initial TLS connection's exporter keying material and the specific request context.
2. **Extension scoping**: When responding to an Authenticator Request, the `Certificate` message MUST include only extensions present in that request (otherwise, only extensions from the initial `ClientHello`).
3. **Replay & validation hygiene**: Validators MUST reject authenticators whose `certificate_request_context` (0..255 octets) was already accepted in an earlier authenticator, treat empty authenticators as invalid, and use constant-time comparisons for MAC and signature verification.

## 3. Primary Sources

- RFC 9261 -- Exported Authenticators in TLS: https://www.rfc-editor.org/info/rfc9261/
- RFC 9261 Full Text: https://www.rfc-editor.org/rfc/rfc9261
  RFC 9261 defines **Exported Authenticators (EAs)**, a mechanism allowing either peer on an established TLS or DTLS connection to generate a structured, connection-bound proof of certificate possession _after_ the initial handshake and transmit it at the application layer (for example, over HTTP/2 or HTTP/3 frames or secondary channels):
- **Protocol prerequisites**: Works with **TLS 1.3 / DTLS 1.3** (RFC 8446) and **TLS 1.2 / DTLS 1.2** _only_ when the **RFC 7627** extended session-hash extension was negotiated (to prevent key-synchronization attacks). Older TLS/DTLS 1.0 and 1.1 connections are excluded.
