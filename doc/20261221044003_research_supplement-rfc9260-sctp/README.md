# Research Supplement: RFC 9260 -- Stream Control Transmission Protocol (SCTP)

- **Batch**: `21513-b475` (`offset-producer-seat`, Track B: `B631-B633`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - R. Stewart, M. Tuxen, and K. Nielsen, _Stream Control Transmission Protocol_, IETF RFC 9260, Proposed Standard, June 2022 (obsoletes RFC 4960, RFC 6096, RFC 7053): https://www.rfc-editor.org/rfc/rfc9260.html
  - RFC Editor info page: https://www.rfc-editor.org/info/rfc9260/
  - DOI: https://doi.org/10.17487/RFC9260

## Overview

RFC 9260 is the consolidated base specification for the Stream Control Transmission Protocol (SCTP), a reliable, message-oriented transport protocol running directly over IP (or encapsulated over UDP/DTLS in WebRTC data channels). It obsoletes RFC 4960 along with its checksum and errata updates (RFC 6096 and RFC 7053).

## Core Protocol Mechanisms

1. **Message Boundaries and Multi-Streaming**: Unlike TCP's single byte stream, SCTP preserves application message boundaries and multiplexes independent streams within one association. Packet loss on one stream does not stall delivery on other streams (eliminating cross-stream head-of-line blocking), and individual messages may opt into unordered delivery.
2. **Bundling, Fragmentation, and Integrity**: SCTP packets carry a common header followed by one or more control or `DATA` chunks. Multiple small user messages can be bundled into one packet, large messages are fragmented to fit the discovered Path MTU, and every packet is protected by a 32-bit CRC32c checksum.
3. **Four-Way State-Cookie Handshake**: Association setup uses `INIT`, `INIT ACK`, `COOKIE ECHO`, and `COOKIE ACK`. The responder encodes association state into an authenticated state cookie returned in `INIT ACK` and allocates TCB resources only after receiving a valid `COOKIE ECHO`, resisting SYN-flood resource exhaustion.
4. **Verification Tags and Multi-Homing**: Every packet carries a 32-bit Verification Tag negotiated during association setup to defend against off-path injection and blind spoofing. An association can bind multiple IP addresses per endpoint, using heartbeat probing and primary-path failover for network-path resilience.

## Relevance to `developing-today/code`

- **Transport Abstraction Design**: Contrasting SCTP's chunk framing, per-stream sequencing, and optional unordered delivery with TCP and QUIC clarifies which semantics belong in a transport layer versus application-level framing.
- **DoS-Resilient Handshakes**: The stateless cookie pattern in `INIT ACK` / `COOKIE ECHO` is a canonical reference for preventing unauthenticated memory allocation in custom network listeners.
