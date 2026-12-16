# Research Supplement: REST, WebSocket, GraphQL & Quantitative Latency Budgets (Track E §1 & §3)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md` (§1 _Evidence-Backed Audit of ID's Current Protocol Support on `main`_ & §3 _Quantitative Latency Honesty & Budgets_, `IDEA-0454`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `E7` (HTTP/REST semantics & conditional caching), `E8` (WebSocket framing, backpressure & HTTP/3 QUIC trade-offs), `E9` (Capability-safe GraphQL subset & quantitative latency/tick budgets)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track E established `ID-ENV/1` as the canonical transport-independent envelope and audited `pkgs/id`'s REST, WebSocket, and GraphQL surfaces. This supplement deepens §1 and §3 with primary-specification constraints from IETF `RFC 9110` (HTTP Semantics), `RFC 6455` (WebSocket), `RFC 9114` (HTTP/3), and the GraphQL October 2021 Specification so that `id` gateways and `app.toml` latency declarations encode exact protocol invariants rather than rules of thumb.

## 2. HTTP / REST Semantics & Capability-Safe Caching (`E7`)

Under [IETF RFC 9110 — HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110):

1. **Method Safety & Idempotency**: `GET` and `HEAD` MUST be side-effect-free (§9.2.1); `PUT` and `DELETE` MUST be idempotent (§9.2.2). For `ID-ENV/1` over REST, state-mutating world actions MUST carry a client-generated idempotency token inside the signed envelope so HTTP retries after gateway timeouts cannot double-apply ticks or ledger transitions.
2. **Conditional Requests & Strong ETags**: `RFC 9110` §13 defines `If-None-Match` and `If-Match` preconditions. Mapping content-addressed `BLAKE3` hashes of Track B snapshots directly to strong `ETag` values gives REST-only agents zero-cost `304 Not Modified` polling for turn-based worlds and optimistic concurrency control (`412 Precondition Failed`) on writes without inventing custom version headers.
3. **Cache-Control & Capability Isolation**: Capability-bearing responses (e.g., per-viewer projections in hidden-information games) MUST emit `Cache-Control: private, no-store` or `Vary: Authorization` so shared proxies never leak another viewer's projection.

## 3. WebSocket Framing, Backpressure & HTTP/3 QUIC (`E8`)

Comparing [IETF RFC 6455 — The WebSocket Protocol](https://datatracker.ietf.org/doc/html/rfc6455) against [IETF RFC 9114 — HTTP/3](https://datatracker.ietf.org/doc/html/rfc9114):

| Dimension                      | WebSocket (`RFC 6455` over TCP/TLS)                                                               | HTTP/3 (`RFC 9114` over QUIC)                                                    | Implication for `id` `ID-ENV/1`                                                                                                                                       |
| ------------------------------ | ------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Framing                        | Binary/text message frames with 2–14 byte header overhead and client-to-server masking (§5.2–5.3) | Independent multiplexed QUIC streams; no cross-stream head-of-line blocking (§4) | Use binary WebSocket frames (`opcode 0x2`) for `Postcard` envelopes; map independent world subscriptions to distinct QUIC streams when on Iroh/H3                     |
| Liveness & Half-Open Detection | Control frames `Ping` (`0x9`) / `Pong` (`0xA`) (§5.5.2–5.5.3)                                     | QUIC idle timeout + transport-level keepalives                                   | Enforce bounded `Ping`/`Pong` deadlines on browser WS gateways to evict stalled spectators and bound per-connection send buffers                                      |
| Head-of-Line Blocking          | Single TCP stream stalls all multiplexed world channels on packet loss                            | Packet loss stalls only the affected QUIC stream                                 | Real-time 20–60 Hz action worlds SHOULD prefer Iroh/QUIC datagrams or WebTransport; WebSocket over TCP MUST bound outbound queue depth and drop stale cosmetic frames |

## 4. Capability-Safe GraphQL & Quantitative Latency Budgets (`E9`)

From the [GraphQL Specification (October 2021)](https://spec.graphql.org/October2021/):

1. **Query Cost, Depth & Alias Bounding**: GraphQL allows arbitrary field aliasing (§2.7) and recursive fragment/selection nesting (§2.8). Any `id` GraphQL gateway exposing Track B/C graphs MUST enforce static depth limits, alias caps, and a pre-execution cost budget charged against the caller's `QuotaCap` before executing resolvers.
2. **Persisted Queries & Introspection Gating**: Disabling open schema introspection on capability-scoped endpoints (or scoping `__schema` to the caller's attenuated capability set) prevents authority-surface enumeration while allowing persisted query hashes for static clients.
3. **Quantitative Latency Honesty (`IDEA-0454`)**:
   - **Turn-based worlds** (Chess, Poker, Tic-Tac-Toe): End-to-end RTT budget `<= 1,000 ms` — achievable over REST `GET` + `If-None-Match` polling or SSE/WebSocket.
   - **Soft real-time / strategy worlds** (1–5 Hz ticks): End-to-end RTT budget `<= 200 ms` — requires persistent WebSocket (`RFC 6455`) or HTTP/3 stream; REST polling exceeds budget due to per-request framing and poll interval jitter.
   - **Action / rollback worlds** (20–60 Hz ticks, `16.67 ms`–`50 ms` frame budget): Requires sub-50 ms one-way latency with no TCP head-of-line blocking (Iroh/QUIC or WebRTC DataChannels). `app.toml` SHOULD declare `min_transport_class` and `max_rtt_ms` so clients refuse or degrade honestly instead of silently desyncing.

## 5. Primary Sources (Verified Live 2026-12-11)

- [IETF RFC 9110 — HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110)
- [IETF RFC 6455 — The WebSocket Protocol](https://datatracker.ietf.org/doc/html/rfc6455)
- [GraphQL Specification (October 2021)](https://spec.graphql.org/October2021/)
- [IETF RFC 9114 — HTTP/3](https://datatracker.ietf.org/doc/html/rfc9114)
