# Research Supplement: RFC 8094 -- DNS over Datagram Transport Layer Security (DTLS)

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b426` / Track E / `E565-E567`
- Primary Source: https://www.rfc-editor.org/info/rfc8094/

## Overview

RFC 8094 (T. Reddy, D. Wing, P. Patil; February 2017; Experimental) specifies
DNS over DTLS (DoDTLS) to encrypt UDP-based DNS transactions on port **853**
(the same port allocated for DNS over TLS in RFC 7858). While DNS over TLS
(RFC 7858) protects TCP DNS queries, DoDTLS targets UDP queries to preserve
datagram semantics without TCP head-of-line blocking.

## Transport and Performance Characteristics

- **No head-of-line blocking**: Because DTLS runs over UDP, independent DNS
  queries recover from packet loss and reordering without stalling subsequent
  queries behind a lost TCP segment.
- **Handshake latency**: Sending the first DNS query over DTLS requires fewer
  round trips than establishing a fresh TCP + TLS session (even TCP Fast Open
  in RFC 7413 only helps on subsequent connections).
- **Path MTU and Anycast considerations**: Implementations must account for
  DTLS record overhead relative to Path MTU (PMTU) to avoid IP fragmentation,
  and handle anycast server topologies carefully where DTLS session state may
  not be shared across nodes.

## Usage Profiles and Fallback Order

RFC 8094 references Strict and Opportunistic privacy profiles (expanded in
RFC 8310), establishing the preference order:

1. Encrypted DNS messages with an authenticated server.
2. Encrypted DNS messages with an unauthenticated server.
3. Plaintext DNS messages (permitted only under Opportunistic mode).

## Spec-Gen Takeaways

- Keep UDP/DTLS port 853 framing distinct from TCP/TLS port 853 framing (which
  uses a 2-octet DNS message length prefix) and account for DTLS record
  expansion when setting EDNS0 UDP payload sizes.
- Include DTLS handshake rate-limiting and cookie-exchange checks in server
  DoS-mitigation specifications.
