# HTTP SYNC (`draft-chauhan-http-sync`, Dec 2026), Multi-Access MoQ (`MultiMoQ`), & AI Agent-to-Agent over MoQT (`draft-a2a-moqt-transport`) for `id` & `fleet` (2026)

- **Lane**: `research-library-lane2` (Decentralization & Protocols)
- **Batch**: `research-library-lane2-b137-v1`
- **Date**: 2026-12-28
- **Status**: Living Research Reference
- **Related Tracking**: `Refs #20785`

## 1. Executive Summary

Late 2026 brought two complementary advances across the HTTP synchronization and QUIC pub/sub ecosystems that directly impact `developing-today/code` (`id` local-first sync and `fleet` edge/agent control planes):

1. **Multi-Resource HTTP Synchronization (`draft-chauhan-http-sync`, Dec 6, 2026)**: Introduces a cacheable, single-round-trip HTTP synchronization mechanism built on the **`QUERY`** method (**`RFC 10008`**) and **`multipart/mixed`** (`RFC 2046`) responses. Clients send a set of resource identifiers paired with opaque version tokens, omit unchanged resources from responses, and remain directly wire-compatible with the **Version and Parents** model defined by **Braid-HTTP** (`draft-toomim-httpbis-braid-http-05`, Sep 15, 2026). This fills the missing multi-resource batch-catchup gap between single-resource Braid subscriptions and edge-cacheable CDN/proxy infrastructure.
2. **Production MoQT (`draft-ietf-moq-transport-23`), Multi-Access Multiplexing (`MultiMoQ`, `arXiv:2608.06102`), & Non-Media Agent Transport (`draft-a2a-moqt-transport`)**: While `draft-ietf-moq-transport-23` (Nov 2, 2026) slipped past its December 2026 IESG hand-off toward a **2027 RFC**, production deployments (Meta Instagram Live ingest, Cloudflare's global MoQ relay across **330+ cities**, and `wave-av/wave-moq-edge` on Workers + Durable Objects) have crystallized hard architectural boundaries between WebRTC, MoQ relays, and HLS/DASH. Simultaneously, **`MultiMoQ`** extends Rust **`moq-lite`** (`kixelated/moq`) with dual-queue transmission watchdogs and client-driven multi-access path multiplexing, and **`draft-a2a-moqt-transport`** repurposes MoQT as a low-latency pub/sub bus for **AI Agent-to-Agent (A2A)** messaging.

## 2. IETF HTTP `SYNC` (`draft-chauhan-http-sync`, Dec 2026) & Braid-HTTP Compatibility

### 2.1 Protocol Mechanics (`RFC 10008` `QUERY` + `multipart/mixed`)

Published on **December 6, 2026** (expiring June 9, 2027), [`draft-chauhan-http-sync`](https://datatracker.ietf.org/doc/draft-chauhan-http-sync/) (_"SYNC: Consistent, Cacheable Synchronization of Many HTTP Resources"_) addresses a classic weakness of REST and per-URL state sync: fetching or validating dozens of interrelated resources typically requires either N parallel conditional `GET` requests (destroying cross-resource snapshot consistency) or uncacheable `POST` RPC endpoints (bypassing HTTP intermediaries).

Key protocol properties verified from the December 2026 draft:

- **HTTP `QUERY` Method (`RFC 10008`)**: Clients issue a safe, idempotent, cacheable `QUERY` request to a designated _sync resource_ carrying a request body that enumerates the target resources and the client's last-known version for each. Because `QUERY` is safe and cacheable by specification, HTTP caches and CDNs can normalize and reuse responses for identical sync requests.
- **Opaque Version Equality & `BRAID-VERSIONS` Alignment**: Clients treat version identifiers as opaque strings tested for equality only. Crucially, the draft specifies that these version tokens are **directly compatible with the Version and Parents model of `BRAID-VERSIONS`**, enabling a clean handoff between `draft-chauhan-http-sync` batch catch-up and live streaming updates via [`draft-toomim-httpbis-braid-http-05`](https://datatracker.ietf.org/doc/active/) (Sep 15, 2026).
- **Delta-Only `multipart/mixed` (`RFC 2046`) Responses**: The sync server evaluates the requested resource set against a consistent snapshot, **omits unchanged resources** from the response payload, and returns changed resources as individual body parts inside a **`multipart/mixed`** (`RFC 2046`) container.

### 2.2 Complementary Fit with Braid-HTTP & Local-First `id` Sync

| Capability                      | Single-Resource Braid-HTTP (`draft-05`)             | Multi-Resource HTTP `SYNC` (`draft-chauhan-http-sync`)        | Combined Pattern for `id`                                                        |
| ------------------------------- | --------------------------------------------------- | ------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Primary HTTP Verb               | `GET` / `PUT` with `Subscribe` & `209 Subscription` | `QUERY` (`RFC 10008`) against a sync resource                 | `QUERY` for cold-start/reconnect batch catch-up; Braid `Subscribe` for live tail |
| Multi-Resource Consistency      | Per-URL DAG (`Version` / `Parents`)                 | Single-round-trip consistent multi-resource snapshot          | Shared `BRAID-VERSIONS` opaque IDs avoid translation layers                      |
| Unchanged Payload Overhead      | Conditional `GET` / ETag per URL                    | Unchanged resources omitted automatically                     | Minimizes mobile/edge wake-up bytes after offline sleep                          |
| Response Framing                | Single stream / `209` multiresponse                 | `multipart/mixed` (`RFC 2046`), one part per changed resource | Standard MIME parsing without custom binary framing                              |
| Intermediary / CDN Cacheability | Stream-oriented; proxy-sensitive                    | Safe, idempotent `QUERY` designed for HTTP caches             | Enables Cloudflare/edge caching of popular read-heavy snapshots                  |

## 3. Media over QUIC (`MoQT` `draft-23`), Relay Economics, & Production Boundaries

### 3.1 Standardization Status & Wire Interop Reality (Late 2026)

- **`draft-ietf-moq-transport-23`** (published **November 2, 2026**, expiring May 6, 2027; editors Ian Swett / Google and Alan Frindell / Meta) defines publish/subscribe transport over QUIC and WebTransport ([IETF Datatracker `draft-ietf-moq-transport`](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)).
- The December 2026 IESG hand-off slipped, pushing the expected RFC publication into **2027**.
- **Wire-Version Skew in Production**: While the IETF draft sits at `draft-23`, live edge relays lag several revisions behind to maintain client compatibility:
  - **Cloudflare Global MoQ Relay**: Launched August 22, 2025 across **330+ cities** ([Cloudflare MoQ Blog](https://blog.cloudflare.com/moq)); as of late December 2026, Cloudflare's free beta relay recommends **`draft-18`** ([Forasoft MoQ Architecture Dec 23, 2026](https://www.forasoft.com/blog/article/moq-application-development-architecture)).
  - **Edge Serverless Relays**: Community implementations such as `wave-av/wave-moq-edge` run MoQ Transport relays on **Cloudflare Workers + Durable Objects** supporting `draft-07` through `draft-17` ([GitHub `media-over-quic`](https://github.com/topics/media-over-quic)).
  - **Production Scale Validation**: Meta runs Instagram Live ingest over MoQ, and production relay fan-out routinely achieves **`200`–`400 ms`** glass-to-glass latency for thousands of concurrent viewers ([Forasoft Dec 23, 2026](https://www.forasoft.com/blog/article/moq-application-development-architecture)).

### 3.2 Hard Engineering Trade-Offs & Audience Decision Thresholds

Production MoQ evaluations from December 2026 highlight several non-obvious constraints that must govern protocol selection in `id` and `fleet`:

| Workload / Audience Profile               | Target Latency | Recommended Transport     | Key Constraint / Rationale                                                                        |
| ----------------------------------------- | -------------- | ------------------------- | ------------------------------------------------------------------------------------------------- |
| `< 1,000` concurrent, two-way interactive | `< 250 ms`     | **WebRTC**                | Mature NACK/RTCP, ICE/TURN traversal, built-in browser congestion control                         |
| `1,000`–`10,000` concurrent live          | `200`–`500 ms` | **Benchmark MoQ vs. SFU** | Relay cost vs. WebRTC SFU fan-out cost crossover zone                                             |
| `> 10,000` one-to-many broadcast          | `200`–`500 ms` | **MoQ Relay**             | Relays fan out a single ingest stream to thousands without SFU state explosion                    |
| Any scale requiring strict DRM            | `>= 2 s`       | **HLS / DASH**            | `draft-ietf-moq-secure-objects` provides per-object E2EE, **not** Widevine/PlayReady/FairPlay DRM |

Critical MoQ implementation gotchas to enforce in code:

- **Never Multiplex Audio and Video on One QUIC Stream**: Because MoQ omits WebRTC-style NACK/RTCP retransmission control loops, sharing a single QUIC stream between audio and video induces head-of-line blocking and breaks independent priority drop policies; isolate audio and video onto separate QUIC streams/tracks ([Forasoft Dec 23, 2026](https://www.forasoft.com/blog/article/moq-application-development-architecture)).
- **Unfinished Relay Congestion / Server-Side ABR**: As of September–December 2026, standardized server-side ABR and end-to-end relay congestion feedback remained incomplete across drafts, pushing bitrate/quality adaptation onto client-side track switching or application-layer watchdogs.

## 4. `MultiMoQ` (`arXiv:2608.06102`) & Non-Media `draft-a2a-moqt-transport`

### 4.1 `MultiMoQ`: Dual-Queue Watchdogs & Client-Driven Multi-Access Multiplexing

Published August 6, 2026, [`MultiMoQ` (`arXiv:2608.06102`)](https://arxiv.org/html/2608.06102) extends the Rust **`moq-lite`** (`kixelated/moq`) transport and **Hang** media framing layer to survive heterogeneous/lossy multi-path networks without requiring core relay rewrites:

1. **Freshness-Maintained Pending Queue + Active Queue with Transmission Watchdog**: Decouples newly arriving media groups from currently transmitting streams. Stale groups in the pending queue are pruned for freshness while a transmission watchdog bounds stall duration on degraded paths.
2. **Client-Driven Multi-Access Path Multiplexing**: Clients dynamically stripe or failover subscriptions across alternate network interfaces (e.g., Wi-Fi + cellular or dual-ISP links) rather than waiting for single-path QUIC connection migration.
3. **Evaluation**: Benchmarked in a **96-client Mininet topology** against DASH and standard single-path MoQ, demonstrating improved resilience and lower stall latency under constrained/multi-access conditions.

### 4.2 `draft-a2a-moqt-transport`: MoQT Beyond Video for AI Agent-to-Agent Messaging

MoQT's track/group/object pub/sub abstraction is increasingly adopted outside media streaming. Alongside the **Media Streaming Format (MSF)** (`draft-ietf-moq-msf`) and `moq-lite`, **`draft-a2a-moqt-transport`** maps **AI Agent-to-Agent (A2A)** communication onto MoQT ([TAGVS MoQ Wiki Apr 2026](https://community.tagvs.com/contentview/Wiki/2447376457)).

Why MoQT is compelling for `fleet` agent/telemetry control planes alongside NATS:

- **Browser-Native WebTransport Reach**: Agents or operator consoles running inside browsers can subscribe directly to live agent event tracks over WebTransport without WebSocket head-of-line blocking.
- **Group-Scoped Priority & Freshness Dropping**: Telemetry, streaming token chunks, and intermediate agent state can be grouped per turn/task so relays automatically drop stale intermediate frames under backpressure while preserving final state objects.
- **Division of Labor with NATS JetStream**: Keep **NATS JetStream** for durable, strongly ordered backend work queues and post-quantum internal mesh routing, while evaluating **MoQT (`moq-lite` / `draft-a2a-moqt-transport`)** for browser-facing, fan-out, and loss-tolerant real-time streams (live agent traces, remote terminal/display feeds, multi-viewer `fleet` observability).

## 5. Architectural Recommendations for `id` & `fleet`

1. **Adopt `draft-chauhan-http-sync` (`QUERY` + `multipart/mixed`) as the Batch Catch-Up Companion to Braid-HTTP**: For `id` workspaces with dozens of small CRDT/document endpoints, pair opaque `BRAID-VERSIONS` tokens with a `QUERY`-based `/sync` endpoint so reconnecting clients reconcile all changed resources in one cacheable round trip before opening live subscriptions.
2. **Pin Explicit MoQT Draft Versions at the Relay Boundary**: Because Cloudflare's beta relay targets **`draft-18`**, `wave-moq-edge` targets `draft-07`..`draft-17`, and IETF `draft-ietf-moq-transport` is at **`draft-23`** (with RFC expected in 2027), encapsulate MoQ framing behind an adapter trait in Rust (favoring `moq-lite` / `web-transport-iroh` alignment) rather than leaking draft-specific wire types into `id` or `fleet` domain logic.
3. **Enforce Separate QUIC Streams per Track & Dual-Queue Watchdogs**: Apply `MultiMoQ`'s freshness-bounded pending queue + active transmission watchdog pattern for any live telemetry or media track over unreliable mobile/multi-homed links, and strictly forbid multiplexing audio and video onto one QUIC stream.
4. **Apply Hard Transport Selection Thresholds**: Default to WebRTC for `< 1,000` interactive two-way peers, MoQ relays for `> 10,000` sub-second fan-out or browser-native A2A streaming (`draft-a2a-moqt-transport`), and HLS/DASH whenever commercial DRM is mandatory.

## 6. Related Catalog Entries

- [Braid-HTTP (`draft-05`): Subscriptions, `209` Multiresponse, DAG Versions, & Merge Types (2026)](./braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md)
- [Cloudflare `moq-rs` (`draft-18`) vs. `moq-dev` `moq-lite` & WebTransport WGLC Wire Interop (2026)](./cloudflare-moq-rs-draft18-vs-moq-dev-moq-lite-and-webtransport-wglc-wire-interop-2026.md)
- [`moq-dev` `web-transport` Workspace: `web-transport-iroh`, `noq`, `qmux`, & UniFFI vs. `wtransport` for `id` (2026)](./moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026.md)
- [Hyperium `h3` (2025–2026): Rust HTTP/3 QPACK Header Accordions, DoS Frame Panics, & WebTransport Gaps vs. `quiche`, `neqo`, & `wtransport`](./hyperium-h3-2025-2026-rust-http3-qpack-header-accordions-dos-frame-panics-and-h3-webtransport-gaps-vs-quiche-neqo-and-wtransport-for-id-and-fleet-2026.md)
- [NATS Server `2.15.4`: Post-Quantum `ML-DSA-44`/`X-Wing`, Auth Callout, JetStream Durability, & Jan 2027 Release Policy (2026)](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md)
- [Automerge `3.5` vs. Loro `1.20` vs. Yjs `13.6` CRDT Comparison (2026)](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)

## 7. Primary Sources

- [IETF Datatracker — `draft-chauhan-http-sync` (Dec 6, 2026)](https://datatracker.ietf.org/doc/draft-chauhan-http-sync/)
- [IETF Active Internet-Drafts (`draft-toomim-httpbis-braid-http-05`, Sep 15, 2026)](https://datatracker.ietf.org/doc/active/)
- [IETF Datatracker — `draft-ietf-moq-transport` (`draft-23`, Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)
- [Forasoft — MoQ Application Development & Architecture (Dec 23, 2026)](https://www.forasoft.com/blog/article/moq-application-development-architecture)
- [Cloudflare Blog — Media over QUIC (Aug 22, 2025)](https://blog.cloudflare.com/moq)
- [GitHub Topic — `media-over-quic` (`wave-av/wave-moq-edge`)](https://github.com/topics/media-over-quic)
- [`MultiMoQ`: Multi-Access Media over QUIC (`arXiv:2608.06102`, Aug 6, 2026)](https://arxiv.org/html/2608.06102)
- [TAGVS MoQ Wiki — MSF, `moq-lite`, & `draft-a2a-moqt-transport` (Apr 2026)](https://community.tagvs.com/contentview/Wiki/2447376457)
