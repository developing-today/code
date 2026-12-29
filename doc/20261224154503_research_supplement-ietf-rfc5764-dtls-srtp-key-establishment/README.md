# Research Supplement: IETF RFC 5764 -- DTLS-SRTP Key Establishment

- **Batch / Cells**: `21513-b638` (Track C: `C844-C846`)
- **Primary Source**: D. McGrew and E. Rescorla, _Datagram Transport Layer Security (DTLS) Extension to Establish Keys for the Secure Real-time Transport Protocol (SRTP)_, IETF RFC 5764 (Proposed Standard, May 2010) -- https://www.rfc-editor.org/info/rfc5764/
- **Related Update**: M. Petit-Huguenin and G. Salgueiro, _Multiplexing Scheme Updates for Secure Real-time Transport Protocol (SRTP) Extension for Datagram Transport Layer Security (DTLS)_ (RFC 7983)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Architecture and Handshake (`use_srtp`)

DTLS-SRTP combines a point-to-point **DTLS** handshake for peer authentication and key agreement with **SRTP/SRTCP** (RFC 3711) as the media record layer:

- **Extension negotiation**: The DTLS client includes the `use_srtp` extension in `ClientHello`, listing supported `SRTPProtectionProfile` values and optional Master Key Identifier (`MKI`); the server selects one profile in `ServerHello`.
- **Key export**: Once the DTLS handshake completes, both endpoints derive SRTP/SRTCP master keys and salts from the DTLS session via TLS keying material exporters (`EXTRACTOR-dtls_srtp`).
- **Strict readiness gate**: Within each RTP session, SRTP processing MUST NOT begin before the DTLS handshake completes.

## 2. Data Protection and Framing Semantics

- **Direct SRTP wire framing**: Unlike ordinary DTLS application data, media packets are NOT wrapped in DTLS record headers; each SRTP/SRTCP packet is transmitted directly as a single UDP datagram using the RTP sequence number (not the DTLS sequence number).
- **Symmetric RTP and port muxing**: Symmetric RTP is RECOMMENDED so a single DTLS-SRTP association protects both inbound and outbound RTP flows. RTP and RTCP MAY be multiplexed on a single UDP port (RFC 5761).
- **SSRC association mapping (Section 5.1.2)**: Receivers maintain a dynamic `(endpoint, SSRC) -> DTLS-SRTP association` table. For an unknown SSRC arriving at an endpoint, the receiver attempts decryption/verification against each active DTLS-SRTP association for that endpoint and caches the matching association, permitting new SSRCs and RTP translators dynamically.
- **Multi-party scope**: Because DTLS is point-to-point, DTLS-SRTP protects unicast links (including individual participant legs to an RTP mixer/conference bridge).

## 3. Demultiplexing and Sequence-Number Interactions

- **Protocol demultiplexing**: RFC 5764 Section 5.1.2 defined first-byte demultiplexing on a shared UDP port for STUN, DTLS, and SRTP/SRTCP (later updated by RFC 7983 to resolve IANA codepoint overlap with TURN channels and ZRTP).
- **Record-type MAC defense**: Because the DTLS record content type is covered by the DTLS MAC, injected SRTP packets are rejected as unknown DTLS record types on the handshake channel.
- **Disjoint sequence spaces**: Because SRTP and DTLS sequence numbers are independent, DTLS control records (alerts, rehandshakes) cannot be strictly ordered against individual SRTP media packets.

## 4. Implementation Checklist

- **Handshake barrier**: Drop or buffer outbound/inbound SRTP until `use_srtp` negotiation and DTLS `Finished` verification succeed.
- **RFC 7983 demux table**: Implement the updated RFC 7983 first-byte ranges when multiplexing STUN/TURN, DTLS, and SRTP/SRTCP on one UDP socket.
- **Certificate fingerprint verification**: Bind DTLS peer certificates to signaling-layer `a=fingerprint` attributes (RFC 5763 / RFC 8122) to prevent MITM attacks.
