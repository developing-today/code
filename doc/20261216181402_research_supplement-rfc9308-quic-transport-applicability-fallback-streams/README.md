# Research Supplement: RFC 9308 -- Applicability of the QUIC Transport Protocol

- **Track / Cells**: Track E (`E346`-`E348`)
- **Batch**: `21513-b262`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

RFC 9308 (IETF Informational RFC, published September 2022; authors Mirja Kuehlewind and Brian Trammell) provides operational and protocol-design guidance for application protocols built on top of QUIC (RFC 9000) or HTTP/3. Rather than redefining wire syntax, RFC 9308 details the practical caveats every QUIC-based application must engineer around: mandatory transport fallback when UDP is blocked, stream-to-message mapping trade-offs, explicit 0-RTT replay profiles, error-signaling scope, ACK efficiency, and connection migration coordination.

## 2. Key Engineering Caveats

1. **The Necessity of Non-Downgrading Fallback (Section 2)**:
   - Because roughly 3% to 5% of Internet networks block UDP traffic, every QUIC application MUST either accept connectivity failure on such paths or implement fallback (e.g., TLS 1.3 over TCP for HTTP).
   - Fallback MUST NOT silently weaken confidentiality or integrity guarantees; if TLS over TCP is also blocked, aborting and surfacing the error is recommended over silent cleartext downgrade.
   - Applications relying on QUIC stream multiplexing or 0-RTT must degrade gracefully when falling back to TCP (which lacks native stream multiplexing and frequently has TCP Fast Open blocked by middleboxes).
2. **Stream Design Principles (Section 4)**:
   - **Single stream = ordering**: Place data requiring strict in-order delivery on the same stream.
   - **Multiple streams = concurrency**: Place independent messages on separate streams to eliminate cross-stream head-of-line blocking; there is no delivery ordering guarantee across distinct streams.
   - **Partial Reliability Emulation**: Mapping one message per stream lets an endpoint expire stale unacknowledged messages via `RESET_STREAM` or `STOP_SENDING`.
3. **0-RTT Replay Profiles and Padding**:
   - Applications MUST explicitly opt in to 0-RTT and define a replay-safety profile specifying which operations are safe under replay (mirroring RFC 8470 for HTTP).
   - QUIC uses padding for handshake path validation (minimum datagram size), post-migration validation, and DPLPMTUD; implementations may also expose application-level padding controls to reduce traffic-analysis leakage.
4. **Error Signaling, ACK Frequency, and Connection Migration**:
   - **Error Scope**: Transport/connection errors terminate the entire connection via `CONNECTION_CLOSE` (with separate frame types for transport vs. application error codes); stream-scoped errors use `RESET_STREAM` / `STOP_SENDING`.
   - **ACK Overhead**: Default QUIC v1 acknowledges every second packet (inherited from TCP); high-throughput workloads may benefit from ACK-frequency extensions to cut CPU and reverse-path packet overhead.
   - **Load-Balanced Migration**: Client connection migration requires server/load-balancer coordination (such as encoding routing state into Connection IDs per QUIC-LB) so migrated packets reach the same backend instance.

## 3. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216181402_research_supplement-rfc9308-quic-transport-applicability-fallback-streams/README.md').read_text(); assert t.isascii()"`

## 4. Primary Sources

- RFC 9308: Applicability of the QUIC Transport Protocol (`https://www.rfc-editor.org/info/rfc9308/`)
- IETF Datatracker (`draft-ietf-quic-applicability-18`): `https://datatracker.ietf.org/doc/draft-ietf-quic-applicability/18/`
- IETF QUIC Working Group overview: `https://quicwg.org/`
