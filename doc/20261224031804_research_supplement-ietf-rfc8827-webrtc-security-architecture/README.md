# Research Supplement: IETF RFC 8827 -- WebRTC Security Architecture

- **Batch**: `21513-b613` (`Track C`, cells `C811-C813`, backfill for released `21513-b612`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - IETF RFC 8827 (Standards Track, January 2021; E. Rescorla) -- https://www.rfc-editor.org/info/rfc8827/
  - IETF Datatracker (`draft-ietf-rtcweb-security-arch`) -- https://datatracker.ietf.org/doc/draft-ietf-rtcweb-security-arch/17/

## 1. Mandatory Media and Data Channel Encryption

RFC 8827 defines the end-to-end browser security architecture for WebRTC:

- **No Plaintext Media**: All audio and video channels MUST be secured via SRTP and SRTCP using DTLS-SRTP key establishment. Plaintext RTP/RTCP and cipher suites with `NULL` encryption modes MUST NOT be negotiated.
- **Data Channel Protection**: Implementations MUST implement RFC 8261 (SCTP encapsulated over DTLS).
- **Origin Key Isolation**: Keying material MUST NOT be shared across browser origins, while security characteristics surfaced to users MUST indicate Forward Secrecy (FS) status and support out-of-band peer verification (such as certificate fingerprints or Short Authentication Strings).

## 2. Device Permissions and Screen Sharing Controls

- **Explicit Consent**: Implementations MUST obtain explicit user consent before granting camera or microphone access, supporting at minimum both one-time and permanent permission models for HTTPS origins.
- **Screen and Window Sharing**: Browsers MUST unambiguously indicate active screen or window sharing in trusted UI chrome, and MUST NOT share non-visible windows even when an application is being shared.

## 3. Web-Based Peer Authentication (IdP Proxy)

To decouple user identity verification from untrusted signaling servers, RFC 8827 defines an isolated browser JavaScript context ("IdP proxy") communicating with `RTCPeerConnection` over a secure message-passing channel. Identity assertions are carried in SDP as JSON objects (RFC 8259) with `"assertion"` and `"idp"` keys cryptographically bound to the peer's DTLS certificate `fingerprint` list (e.g., `sha-256`).
