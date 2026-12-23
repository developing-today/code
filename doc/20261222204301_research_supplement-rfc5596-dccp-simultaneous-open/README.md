# RFC 5596: DCCP Simultaneous-Open Technique for NAT/Middlebox Traversal

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b552` / Track B (`B733-B735`)
- **Primary Sources**:
  - [RFC 5596 -- Datagram Congestion Control Protocol (DCCP) Simultaneous-Open Technique to Facilitate NAT/Middlebox Traversal](https://www.rfc-editor.org/info/rfc5596/)
  - [IETF Datatracker History for RFC 5596](https://datatracker.ietf.org/doc/rfc5596/history/)
  - [IETF DCCP Working Group Documents](https://datatracker.ietf.org/wg/dccp/documents/)

## 1. Scope and Protocol Context

RFC 5596 (Standards Track, September 2009, G. Fairhurst) updates the connection-establishment procedures of [RFC 4340](https://datatracker.ietf.org/wg/dccp/documents/) to support near-simultaneous-open for Datagram Congestion Control Protocol (DCCP) endpoints separated by Network Address Translators (NATs) or stateful firewalls. Because DCCP is both datagram-based and connection-oriented, standard client-initiated passive-open handshakes fail when the server resides behind a middlebox that drops unsolicited inbound packets.

RFC 5596 addresses NAT traversal scenarios including:

1. A private client connecting to a public server.
2. A public client connecting to a private server.
3. Both endpoints behind middleboxes (NA before client DCCP A, NB before server DCCP B), using out-of-band signaling (for example, Session Description Protocol per RFC 4566) to coordinate endpoint addresses and timing.

## 2. Normative Specification (DCCP-Listen Packet)

To punch outbound state through a server-side middlebox without inverting client/server roles, RFC 5596 registers a new DCCP packet type in the IANA DCCP Packet Types Registry:

- **Packet Type**: `DCCP-Listen` (decimal value `10`).
- **Header Constraints**:
  - `CCVal` MUST be zero (no connection has been established).
  - `CsCov` MUST be zero (checksum coverage cannot be negotiated in this state).
  - `X` MUST be `1` (the generic header format is mandatory).
  - Remaining fields (`Res`, `Reserved`) retain their RFC 4340 semantics.

### Server Passive-Open Update (RFC 4340 Section 8.1)

For a fully specified DCCP server endpoint performing a passive-open, the server transmits a `DCCP-Listen` packet toward the expected client address/port before receiving the client's `DCCP-Request`. This outbound packet creates the necessary NAT/firewall binding on NB so the client's incoming `DCCP-Request` can traverse the middlebox. Processing of `DCCP-Listen` by NAT devices themselves is specified in companion document RFC 5597.

### Triggered Retransmission and Security Boundaries

- Receiving a `DCCP-Listen` at the client can trigger an immediate retransmission of `DCCP-Request` without modifying or delaying the standard RFC 4340 open state machine, avoiding unnecessary duplicate `DCCP-Response` traffic when packets cross in flight.
- Because `DCCP-Listen` carries no address-redirection payload and only opens middlebox state for an already-known peer tuple, the method cannot be used to redirect a connection to a different server IP address.

## 3. Architectural Takeaways for Transport & NAT Traversal

- **Role Preservation**: Unlike role-reversal workarounds, `DCCP-Listen` keeps the passive server in the server role while still initiating outbound middlebox pinholes.
- **Minimal State Surface**: Requiring `CCVal = 0`, `CsCov = 0`, and `X = 1` constrains parser complexity and prevents premature feature negotiation before handshake authentication.
- **Out-of-Band Rendezvous Dependency**: Simultaneous-open requires a separate signaling channel (such as SDP) to exchange peer tuples prior to emitting `DCCP-Listen` and `DCCP-Request`.
