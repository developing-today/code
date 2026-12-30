# Research Supplement: IETF RFC 9653 - Zero Checksum for the Stream Control Transmission Protocol

- **Track / Cells**: Track G (`G880-G882`)
- **Batch**: `21513-b666` (`offset-producer-seat`)
- **Primary Source**: IETF RFC 9653, _Zero Checksum for the Stream Control Transmission Protocol_ (September 2024, Standards Track), https://www.rfc-editor.org/info/rfc9653/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9653 defines a backwards-compatible extension allowing Stream Control Transmission Protocol (SCTP) endpoints to omit per-packet CRC32c computation by placing zero in the SCTP checksum field when an alternate lower-layer integrity mechanism -- such as DTLS encapsulation (used in WebRTC data channels) -- already protects packets against corruption. Support is negotiated explicitly during association setup via a new chunk parameter (`Zero Checksum Acceptable`, type `0x8001` / 32769) and gated by an opt-in socket option (`SCTP_ACCEPT_ZERO_CHECKSUM`) that defaults to disabled.

## 2. Core Protocol & API Mechanisms

1. **Capability Negotiation & Backwards Compatibility**:
   - Endpoints announce support for an Alternate Error Detection Method during association setup using chunk parameter `0x8001` (`Zero Checksum Acceptable`), referencing the new IANA SCTP Error Detection Method registry (Specification Required policy, RFC 8126).
   - Endpoints MUST still implement CRC32c to interoperate seamlessly with peers that do not negotiate the extension.
2. **SCTP-over-DTLS Encapsulation**:
   - When SCTP is encapsulated inside DTLS, middleboxes cannot observe or tamper with the inner SCTP header, and DTLS AEAD/MAC authentication provides stronger integrity than CRC32c, eliminating redundant checksum work without weakening transport safety.
3. **Opt-In Socket API (`SCTP_ACCEPT_ZERO_CHECKSUM`)**:
   - Defines a write-only `IPPROTO_SCTP` socket option (`SCTP_ACCEPT_ZERO_CHECKSUM`) taking an unsigned integer (default `SCTP_EDMID_NONE`, disabled) and applying only to future associations on that socket.
   - An implementation may require local upper-layer opt-in for the peer's announced alternate error detection method before sending zero-checksum packets.

## 3. Design Implications for `developing-today/code`

- **Fail-Closed Redundancy Elision**: Whenever a transport or sync layer skips an inner integrity check (e.g., CRC32c) because an outer AEAD channel (DTLS, QUIC, Noise) already authenticates frames, elision must be explicitly negotiated per session and default to disabled (`NONE`) unless the outer layer's protection is cryptographically bound.
- **Registry-Backed Extension Identifiers**: Identifying alternate integrity proofs via a structured enum/registry rather than a bare boolean keeps the negotiation protocol extensible to future encapsulations.
- **WebRTC / P2P Data Channel Efficiency**: For peer-to-peer WebRTC data channels (SCTP over DTLS), supporting RFC 9653 reduces CPU overhead on high-throughput state sync without sacrificing frame integrity.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9653/`), and claims match RFC 9653.
