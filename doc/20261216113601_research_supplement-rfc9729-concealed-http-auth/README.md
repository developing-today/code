# Research Supplement: RFC 9729 -- The Concealed HTTP Authentication Scheme

- **Batch**: `21513-b249` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E328`-`E330`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

Published in February 2025, RFC 9729 (Schinazi, Oliver, and Hoyland) defines the `Concealed` HTTP authentication scheme: a non-probeable, unprompted asymmetric client authentication mechanism bound directly to the underlying TLS connection via TLS Keying Material Exporters. Unlike traditional challenge-response schemes, an origin server never needs to emit a `401 Unauthorized` challenge or nonce that reveals the existence of protected resources to unauthenticated probers.

## Cryptographic Construction & Binding

1. **TLS Session Prerequisite**:
   - Defined exclusively for HTTP over TLS (HTTP/1.1 over TLS, HTTP/2, or HTTP/3 over QUIC-TLS) using TLS 1.3 or TLS 1.2 with RFC 7627 Extended Master Keying (EMS).
   - If a request arrives over a connection lacking these guarantees, the server MUST treat the `Concealed` authentication header as absent.
2. **Exporter Context & 48-Byte Output**:
   - The TLS exporter context binds: `Signature Algorithm` (`s` parameter), `Key ID` (`k` parameter), encoded `Public Key` (TLS 1.3 `UncompressedPointRepresentation` for ECDSA or EdDSA byte string), URI `Scheme`, `Host`, network-byte-order `Port`, and `Realm` (empty if omitted).
   - The exporter produces 48 bytes: the first 32 bytes form `Signature Input`, and the trailing 16 bytes form `Verification` sent alongside the proof so the verifier can confirm both sides derived the same exporter output.
3. **Signature Transcript (Mirroring TLS 1.3 `CertificateVerify`)**:
   - The client signs the concatenation of: 64 bytes of `0x20`, the ASCII context string `"HTTP Concealed Authentication"`, a single `0x00` separator byte, and the 32-byte `Signature Input`.
   - The resulting signature is carried in the `p` parameter of the `Authorization: Concealed ...` header.

## Split Frontend/Backend Architecture & Privacy

- **Frontend/Backend Split**: When a TLS-terminating frontend is separated from the backend holding the authorized `Key ID -> Public Key` map, the frontend forwards exporter material via the `Concealed-Auth-Export` header.
- **Unlinkability**: Requests using per-origin keys are not linkable across distinct origins, and replay of a captured header on another TLS connection fails exporter verification.

## Primary Sources

- [RFC 9729 -- The Concealed HTTP Authentication Scheme](https://www.rfc-editor.org/info/rfc9729/)
- [IETF Datatracker -- `draft-ietf-httpbis-unprompted-auth`](https://datatracker.ietf.org/doc/draft-ietf-httpbis-unprompted-auth/12/)
