# Research Supplement: RFC 9623 -- Implementing Interfaces to Transport Services

- **Batch**: `21513-b660` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H871-H873`)
- **Primary Source**: IETF RFC 9623, *Implementing Interfaces to Transport Services* (TAPS, January 2025) -- https://www.rfc-editor.org/info/rfc9623/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9623 provides non-prescriptive implementation guidance for systems exposing the Transport Services Architecture (RFC 9621) and Transport Services API (RFC 9622). It details how an implementation translates application-level `Preconnection`, `Connection`, and `Listener` objects into runtime protocol-stack racing, connection establishment, and message-oriented data transfer over concrete protocols such as TCP, TLS over TCP, UDP, DTLS, SCTP, QUIC, or HTTP/2.

## 2. Key Implementation Semantics

1. **Snapshot Immutability at Creation**:
   - A `Preconnection` is a mutable bundle of Properties describing application constraints and preferences, but it influences a `Connection` or `Listener` only at the moment of creation.
   - Once `Initiate` or `Listen` is called, the implementation should deep-copy the `Preconnection` Properties so subsequent mutations to the original `Preconnection` cannot alter the created `Connection` or `Listener`.
2. **Deferred Protocol Binding & Candidate Racing**:
   - During establishment, a `Connection` is not immediately bound to a single transport protocol instance because multiple candidate Protocol Stacks may be raced concurrently.
   - Once established, actions and events map onto the winning Protocol Stack, while Connection Properties remain isolated from other Connections outside the same Connection Group.
3. **Connectionless Protocol Mapping**:
   - For connectionless transports such as UDP or UDP-Lite (RFC 8085), Connection establishment is strictly a local operation that binds and filters traffic for the specified local and remote addresses and ports without a wire handshake.

## 3. Relevance to `developing-today/code`

- **Immutable Connection Config Snapshots**: Deep-copying transport configuration at dial/listen time prevents subtle shared-state races when `id-sync` or `fleet` concurrently races QUIC, WebTransport, and TCP/TLS candidates.
- **Connection Group Isolation**: Keeping per-connection properties isolated outside explicit Connection Groups simplifies pooled stream lifecycle management.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9623/
- Companion specifications: RFC 9621 (https://www.rfc-editor.org/info/rfc9621/), RFC 9622 (https://www.rfc-editor.org/info/rfc9622/)
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
