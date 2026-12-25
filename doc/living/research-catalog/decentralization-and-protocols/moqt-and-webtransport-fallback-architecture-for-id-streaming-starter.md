# MOQT & WebTransport Fallback Architecture for `id` Streaming

- **Slug**: `moqt-and-webtransport-fallback-architecture-for-id-streaming-starter`
- **Category**: Real-Time Transport & Fallback Design
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Related Items**:
  - [WebTransport over HTTP/3 (draft-17), Safari 26.4 Baseline & MOQT (draft-23) vs. WHIP (RFC 9725) (2026)](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
  - [`cloudflare/moq-rs` (`draft-18`) vs. `moq-dev/moq` (`moq-lite`) and WebTransport WGLC Wire-Interop Audit (Late 2026)](./cloudflare-moq-rs-draft18-vs-moq-dev-moq-lite-and-webtransport-wglc-wire-interop-2026.md)
  - [`wtransport` 0.6–0.7.2 Rust WebTransport over HTTP/3](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
  - [MOQ Transport (`draft-23`) & WebCodecs Streaming](../protocols-standards/moq-transport-draft23-webcodecs-streaming.md)
  - [HTTP/3, WebTransport, MASQUE & Multipath QUIC (2026)](../protocols-standards/http3-webtransport-masque-multipath-quic-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary & Epistemic Classification

With **WebTransport over HTTP/3** reaching browser Baseline upon **Safari 26.4** (March 2026) and **Media over QUIC Transport (`MOQT`)** reaching **`draft-ietf-moq-transport-23`** (November 2, 2026; IESG publication milestone December 2026), browser-to-Rust real-time data and live media transport no longer forces a binary choice between TCP-blocked WebSockets and heavyweight WebRTC stacks ([IETF `draft-ietf-moq-transport-23`](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/), [Fora Soft WebTransport vs. WHIP/MoQ 2026](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)). However, corporate/carrier **UDP/443 blocking**, **HTTP/2 fallback latency degradation**, and **MOQT wire-draft fragmentation** (`draft-18` in `cloudflare/moq-rs` vs. `moq-lite` in `moq-dev/moq` vs. IETF `draft-23`) require a disciplined, telemetry-instrumented transport ladder for `id` web clients and live streaming features.

| Epistemic Tier | Statements Grounded in This Review |
| :------------- | :--------------------------------- |
| **Verified Facts** | `draft-ietf-moq-transport-23` (Nov 2, 2026; expires May 6, 2027) defines a content-agnostic pub/sub model over raw QUIC and WebTransport using Tracks, Groups, Subgroups, and Objects, with `RFC 9221` QUIC DATAGRAM required on QUIC/H3 sessions; Section 6.2 explicitly notes that WebTransport over HTTP/2 turns datagrams into reliable, ordered TCP-blocked delivery and that MOQT does not define a direct TCP transport ([IETF `draft-ietf-moq-transport-23`](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)). **WHIP** is finalized Proposed Standard **`RFC 9725`** (March 2025) using single HTTP POST SDP offer/answer, HTTP PATCH Trickle ICE/restarts with `ETag`/`If-Match`, and `Link; rel="ice-server"` STUN/TURN signaling ([RFC 9725](https://www.rfc-editor.org/info/rfc9725/)). `cloudflare/moq-rs` (`moq-relay-ietf-v0.8.1`) targets `draft-ietf-moq-transport-18` (`moqt-18` ALPN) and does not yet support `REQUEST_UPDATE` parameters other than `NEW_GROUP_REQUEST` or joining `FETCH` on `PUBLISH`-created subscriptions ([`cloudflare/moq-rs`](https://github.com/cloudflare/moq-rs)). |
| **Vendor / Ecosystem Claims** | `moq-dev/moq` (`moq-lite` 01–07 + `hang`) reports wire interoperability with `moq-transport` drafts 18–22 and hybrid self-hosted + managed CDN (`moq.pro`/Cloudflare) fan-out ([`moq-dev/moq`](https://github.com/moq-dev/moq), [`moq-lite` docs](https://doc.moq.dev/concept/moq-lite)). Industry guides report steady-state browser ingest latencies of ~65 ms for WebTransport+WebCodecs, ~80 ms for MOQT relays, and ~95 ms for WHIP/WebRTC ([Fora Soft 2026](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)). |
| **Speculation & Open Questions** | Exact real-world UDP/443 block rates across `id`'s target enterprise/mobile users remain unmeasured until client fallback telemetry ships. Timing of `cloudflare/moq-rs` convergence from `draft-18` to final post-`draft-23` RFC wire stability (expected 2027) is uncertain and could require an adapter shim or versioned ALPN negotiation window. |

## 2. Architecture, Protocol Mechanics & State Models

### 2.1 Transport Selection & Fallback Ladder for `id`

To prevent silent latency regressions when UDP/443 is dropped or throttled, `id` clients should implement a deterministic, instrumented four-rung ladder separated by **control/data** vs. **live media** workloads:

| Rung | Transport | Target Workload | Trigger / Fallback Condition | Key Trade-Off |
| :--- | :-------- | :-------------- | :--------------------------- | :------------ |
| **Tier 1 (Primary)** | **WebTransport over HTTP/3** (QUIC `RFC 9000` + `RFC 9221` Datagrams) | `id` multiplexed document sync, presence/cursors, custom low-latency streams | Default on Baseline browsers (Chrome, Edge, Firefox, Safari 26.4+) when UDP/443 handshake succeeds within race budget (e.g., 1,500 ms) | Zero cross-stream HoL blocking, 1-RTT setup, QUIC connection migration; requires Rust H3/WT edge (`wtransport` / `quiche`) |
| **Tier 2 (Media Ingest Today)** | **WHIP (`RFC 9725`) over WebRTC** (UDP ICE → TURN/TCP 443) | Sub-second live audio/video contribution from browser to `id` / `fleet` | Immediate production media ingest prior to 2027 MOQT RFC freeze, or when built-in jitter buffer / ICE TURN-over-TCP is required | Standards-track today, built-in TURN/TCP fallback via `Link; rel="ice-server"`, single `MediaStream` (`max-bundle`, `rtcp-mux-only`), no SDP renegotiation |
| **Tier 3 (Data Fallback)** | **WebSocket over HTTP/2 or HTTP/1.1 (TCP/443)** | `id` sync, RPC, telemetry when UDP/443 is blocked | Triggered if WebTransport QUIC handshake times out or falls back to WebTransport-over-H2 (avoiding silent datagram-to-TCP degradation) | Universal corporate firewall traversal; reintroduces TCP HoL blocking and drops unreliable datagram semantics |
| **Tier 4 (One-Way Media Fallback)** | **LL-HLS / CMAF over HTTP/2** | High-fan-out spectator playback when UDP/443 and WebRTC TURN are blocked | Triggered when neither QUIC nor TURN/TCP succeeds for viewers | Universal CDN caching and firewall traversal at the cost of 2–5 s glass-to-glass latency |

### 2.2 MOQT (`draft-ietf-moq-transport-23`) Object & Session State Model

Understanding MOQT's formal state machines is essential before adopting it as `id`'s 2027 unified pub/sub plane ([IETF `draft-ietf-moq-transport-23`](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)):

- **Hierarchical Data Model**:
  - **Full Track Name**: `Track Namespace` (0–32 binary tuple fields, max 4,096 bytes total) + `Track Name` (≥1 byte). Reserved prefixes starting with `.` (`0x2e`), including `.session`, are reserved for transport extensions.
  - **Groups & Subgroups**: Each `Group` is an independent join point (e.g., video GOP or CRDT snapshot epoch). Within a Group, dependent `Objects` share a `Subgroup` mapped 1:1 to a unidirectional QUIC stream (`0b0XX1XXXX`), while independent low-latency frames use `RFC 9221` Datagrams.
  - **Four-State Object Lifecycle**: Receivers/caches track Objects as `Unknown` → `Gone` / `Exists` / `Does Not Exist` (permanent, authoritative). Only the Original Publisher originates `Gone` (e.g., after crash/retention expiry).
- **Control Plane & Session Establishment**:
  - Uses a pair of unidirectional control streams starting with `SETUP` (`0x2F00`) plus per-request bidirectional streams (client uses even Request IDs starting at `0`; server uses odd starting at `1`).
  - **Subscription Join & Fill Semantics**: Subscribers join live tracks cleanly via `SUBSCRIBE` (`LOCATION_FILTER = Next Object`) paired with `FILL_PARAMETERS` to fetch the current Group head on a unidirectional `FETCH_HEADER` (`0x05`) stream—avoiding duplicate delivery while minimizing join latency. Publishers advertising `DYNAMIC_GROUPS` can honor `NEW_GROUP_REQUEST` to emit a fresh keyframe/epoch on demand.
  - **Bounded Staleness & Priority Scheduling**: Strict four-level tie-breaker (`Subscriber Priority` → `Publisher Priority` → `Group Order` → `Fill vs. Subgroup/Object ID`) paired with `SUBGROUP_DELIVERY_TIMEOUT` (timer starts on subgroup `FIN`) and `OBJECT_DELIVERY_TIMEOUT` (checked before transport enqueue; triggers `RESET_STREAM` with `DELIVERY_TIMEOUT` or datagram drop).
  - **Zero-Downtime Drain**: `GOAWAY` (`0x10`) supports both whole-session migration (control stream) and single-request migration (request stream) with an optional `New Session URI` and drain `Timeout`.

### 2.3 UDP/443 Fallback Telemetry Contract

To avoid flying blind on enterprise/cellular fallback rates, every `id` client session should emit structured connection-establishment telemetry (batched over the surviving HTTP/2 or WebSocket control channel):

- `transport_selected`: `wt_h3 | wt_h2 | ws_tcp | whip_udp | whip_turn_tcp | ll_hls`
- `udp_443_probe_ms` and `wt_connect_error_code`: Distinguishes genuine UDP/443 firewall blackholing from TLS/ALPN mismatch or server overload (`503` / `Retry-After`).
- `wt_h2_downgrade_detected`: Explicit boolean when browser WebTransport silently negotiates `h2` over TCP; `id` must disable datagram-assumed fire-and-forget loops (e.g., high-frequency cursor/telemetry ticks) and switch to coalesced stream/WS frames.
- `moqt_draft_negotiated`: Records ALPN / `WT-Available-Protocols` (`moqt-18`, `moq-lite-07`, `moqt-23`, or `none`) for rollout gating.

## 3. Trade-Offs, Failure Modes & Operational Pitfalls

1. **Silent WebTransport-over-HTTP/2 Degradation**: Per Section 6.2 of `draft-ietf-moq-transport-23`, running WebTransport over HTTP/2 forces datagrams onto reliable, ordered TCP streams. Under 2–5% packet loss, queued stale media frames or presence pings cause runaway bufferbloat unless the client detects TCP fallback and applies application-level drop timers.
2. **MOQT Wire-Draft Lockstep Hazard**: `cloudflare/moq-rs` enforces strict draft matching (`moqt-18` ALPN; crates.io versions do not reflect wire draft), while `moq-dev/moq` speaks `moq-lite-01..07` and `moq-transport` 18–22, and the IETF WG is finalizing `draft-23+`. Pinning both client and relay to an explicit wire-draft test matrix is mandatory until RFC publication.
3. **Reverse Proxy & Runtime Bottlenecks**: Traditional Nginx HTTP/3 setups lack native HTTP/3 upstream proxying for WebTransport sessions, and Node.js lacks a built-in native WebTransport server. Terminating WebTransport/MOQT directly on a Rust edge binary (`wtransport`, `quiche`, or `moq-relay-ietf`) avoids double-proxy latency and protocol stripping.
4. **WHIP Signaling Attack Surface (`RFC 9725` Section 5)**: Exposing WHIP endpoints requires rate-limiting `HTTP POST` (SDP/ICE resource exhaustion before DTLS completes), cryptographically random `Location` session URLs (`RFC 9562` UUIDs to prevent IDOR `HTTP DELETE` session hijacking), and `HTTP PATCH` flood controls.
5. **MOQT Relay Resource Exhaustion (`draft-23` Section 7.6 & 15)**: Short-prefix `SUBSCRIBE_NAMESPACE` / `SUBSCRIBE_TRACKS` requests and disjoint subscriber `Range Filters` can amplify relay fan-out state; relays must enforce `MAX_AUTH_TOKEN_CACHE_SIZE`, `MAX_FILTER_RANGES`, `MAX_REQUEST_UPDATES`, and `NAMESPACE_TOO_LARGE` / `CONFLICTING_FILTERS` rejections.

## 4. Benchmarks, Performance & Cross-Platform Implications

- **Latency & Connection Mobility**: WebTransport/QUIC eliminates WebRTC's 1–3 RTT ICE candidate gathering and SDP negotiation, reaching 1-RTT steady state (~65–80 ms end-to-end reported for WebTransport/MOQT vs. ~95 ms for WHIP/WebRTC) and surviving Wi-Fi↔5G handoffs via QUIC connection migration without ICE restart (`HTTP PATCH` in WHIP).
- **Wasm & Browser Ergonomics**: Browser clients running Rust/Wasm or TypeScript use the Baseline `WebTransport` API directly (Streams + Datagrams + `outgoingMaxAge`), paired with WebCodecs for hardware-accelerated H.264/AV1/Opus framing. Because no native browser MOQT API exists yet, MOQT framing runs inside Wasm/TS over WebTransport—keeping the transport abstraction cleanly swappable.
- **Android & Native Clients**: Native Rust clients (Android NDK / desktop / `fleet` agents) bypass HTTP/3 WebTransport overhead and speak **raw QUIC** (`moqt` ALPN) directly via `quinn-rs`, sharing the exact same MOQT object/track state machine and `moq-relay-ietf` infrastructure as browser WebTransport clients.

## 5. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id`**: Adopt the four-rung ladder immediately: terminate **WebTransport over HTTP/3** on `id`'s Rust server (`wtransport` / `quinn-rs`) for browser-to-node sync and real-time collaborative presence, fall back cleanly to **WebSockets over TCP/443** with client-side fallback telemetry whenever UDP/443 is blocked or silently downgraded to H2, and use **WHIP (`RFC 9725`)** for any 2026 sub-second browser media ingest before piloting `moq-transport` / `moq-lite` in 2027.
- **Roc**: Model the transport fallback state machine (`PrimaryH3 -> ProbeTimeout -> FallbackWS | WhipTurnTcp`) and MOQT `ObjectState` (`Unknown | Gone | Exists | DoesNotExist`) as pure, exhaustive Roc tag unions so fallback transitions and timeout policies can be property-tested independent of browser/Rust FFI I/O.
- **Launchpad**: Expose a single `transport_probe` health panel and fallback-rate metric (`wt_h3` vs. `ws_tcp` vs. `whip_turn_tcp`) in Launchpad's client diagnostics view so operators can spot corporate firewall UDP blocks immediately.
- **Super**: Aggregate anonymized client fallback telemetry (`transport_selected`, `udp_443_probe_ms`, `wt_h2_downgrade_detected`, ASN/region) in Super's observability pipeline to guide regional relay placement and decide when MOQT `GOAWAY` migration should trigger.
- **Fleet**: Deploy `moq-relay-ietf` (or `moq-dev/moq` `moq-relay`) alongside `fleet`'s Rust edge proxies with strict `MAX_FILTER_RANGES`, Common Access Token (`moq-cat-mint`) scoping, and `GOAWAY`-driven zero-downtime rolling upgrades so live streams survive node drains.

## 6. Primary Citations

- [IETF `draft-ietf-moq-transport-23` — Media over QUIC Transport (Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)
- [IETF `RFC 9725` — WebRTC-HTTP Ingestion Protocol (WHIP) (Mar 2025)](https://www.rfc-editor.org/info/rfc9725/)
- [Cloudflare `moq-rs` — Rust Implementation of IETF MoQ Transport (`draft-18`, `moq-relay-ietf-v0.8.1`)](https://github.com/cloudflare/moq-rs)
- [`moq-dev/moq` — `moq-lite` and `hang` Media over QUIC Implementation](https://github.com/moq-dev/moq)
- [`moq-lite` Protocol Concept & Draft Interop Reference (`doc.moq.dev`)](https://doc.moq.dev/concept/moq-lite)
- [Fora Soft — WebTransport Explained: vs. WebRTC, WHIP and MoQ in 2026 (Nov 23, 2026)](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)
