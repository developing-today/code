# Research Supplement: RFC 9000 QUIC -- A UDP-Based Multiplexed and Secure Transport (B316-B318)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track B (`B316`-`B318`)
- **Batch / Seat**: `21513-b239` (`offset-producer-seat`)
- **Primary Sources**:
  - RFC 9000: QUIC: A UDP-Based Multiplexed and Secure Transport (May 2021): https://datatracker.ietf.org/doc/html/rfc9000
  - QUIC and HTTP/3 Architecture Analysis (RFC 9000 / RFC 9114): https://safeguard.sh/resources/blog/quic-and-http-3-explained-rfc-9000-and-rfc-9114

## 1. Stream Multiplexing and Flow Control

RFC 9000 defines a connection-oriented, encrypted transport over UDP that folds transport and cryptographic (TLS 1.3 via RFC 9001) handshakes into a single exchange (1-RTT for fresh connections, 0-RTT for resumed connections):

- **Independent streams**: A QUIC connection multiplexes bidirectional and unidirectional byte streams natively. Because streams are ordered independently, loss of a UDP datagram stalls delivery only for the stream(s) carried in that packet, eliminating TCP's cross-stream head-of-line blocking.
- **Two-level flow control**: Credit-based flow control operates at both the per-stream level (preventing one slow stream from starving peers) and the connection level (bounding total buffered bytes across all streams), with explicit concurrency limits on maximum open streams.
- **Packet number spaces**: Separate packet number spaces (`Initial`, `Handshake`, `Application Data`) prevent ambiguity between original transmissions and retransmissions, simplifying loss detection and RTT measurement.

## 2. Connection IDs, Path Validation, and Connection Migration

Unlike TCP's rigid 4-tuple `(src IP, src port, dst IP, dst port)`, QUIC identifies connections using variable-length **Connection IDs (CIDs)**:

- **Connection migration (Section 9)**: Clients can seamlessly migrate across IP addresses or NAT rebindings (for example, Wi-Fi to cellular handoff) without tearing down the connection, using fresh peer-issued CIDs to prevent passive observers from correlating paths.
- **Path and address validation (Section 8)**: Before sending large responses to an unvalidated peer address, endpoints enforce anti-amplification limits and validate reachability via `Retry` tokens during handshake or `PATH_CHALLENGE`/`PATH_RESPONSE` frames during migration.
- **Stateless reset (Section 10.3)**: If an endpoint loses connection state (e.g., after restart), it can send a stateless reset carrying a 16-byte stateless reset token previously advertised with the peer's CID so the peer terminates cleanly rather than timing out.

## 3. Operational and Security Considerations

- **L4 load balancing**: Because source IPs change mid-connection, load balancers must route QUIC packets by Destination Connection ID rather than source 4-tuple, and stateless reset routing must ensure a CID always reaches the backend holding its state (Section 21.11).
- **0-RTT replay**: Early data lacks server freshness; applications must restrict 0-RTT to idempotent or replay-safe operations.
- **IP-based controls**: Services relying on client IP for logging or access control must account for mid-connection address changes.

## 4. Spec-Gen Design Implications

1. **CID-aware routing**: Infrastructure specs terminating QUIC behind anycast or L4 load balancers must specify CID encoding and stateless-reset coordination across backend pools.
2. **Replay-safe 0-RTT policy**: API specs enabling QUIC 0-RTT must explicitly whitelist safe methods and reject non-idempotent early requests.
