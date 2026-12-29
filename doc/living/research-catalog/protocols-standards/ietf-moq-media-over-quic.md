# IETF Media over QUIC (MoQ / `moq-transport`) & Relay Fan-Out Architecture

- **Status:** `Deep Research Complete`
- **Category:** `protocol-standard`
- **Lane:** `lane-2` (`decentralization-protocols`)
- **Tracking Issue(s):** `#20785`, `#28664`, `#28659`, `#13926`, `#28444`
- **Related Entries:** [`webtransport-webrtc.md`](webtransport-webrtc.md), [`../topics-concepts/multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`../software-tools/cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md), [`../software-tools/iroh.md`](../software-tools/iroh.md), [`dtn-bundle-protocol-rfc9171-sneakernet.md`](dtn-bundle-protocol-rfc9171-sneakernet.md)
- **Last Researched:** `2026-12-20`
- **Next Refresh:** `2027-03-20`

## 1. Overview & Motivation

**Media over QUIC Transport (MOQT)** is an IETF publish/subscribe transport protocol running over **QUIC** and **WebTransport** designed to bridge the gap between high-latency CDN video (HLS/LL-HLS, typically 2–6 s glass-to-glass) and expensive per-viewer WebRTC SFU fan-out. By organizing live and on-demand streams into immutable **Objects** routed through stateless/caching **Relays**, MoQ delivers sub-second one-to-many fan-out at CDN economics—and generalizes beyond video to live telemetry, spectator feeds, and agent-to-agent streams.

## 2. Architecture, Data Model & Standards Status (Late 2026)

### Object Hierarchy (`draft-ietf-moq-transport`)

MOQT structures every stream as a four-level hierarchy ([draft-ietf-moq-transport-13](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/13/), [MoQ Draft-23 Status](https://www.forasoft.com/learn/video-streaming/articles-streaming/media-over-quic-moq)):

- **Track:** Named logical sequence of Groups against which subscribers issue `SUBSCRIBE` or `FETCH` requests (publishers register namespaces via `ANNOUNCE`).
- **Group:** Temporal sequence of Objects representing an independent **join point** (e.g., an IDR video keyframe + dependent P-frames, or a game-state checkpoint + tick deltas).
- **Subgroup:** Ordered sequence of Objects within a Group mapped onto a single QUIC unidirectional stream so temporal/priority layers (base video vs. enhancement layers) can be prioritized or dropped independently under congestion without head-of-line blocking across Groups.
- **Object:** Immutable opaque payload identified by `(Track, Group ID, Object ID)`. Relays **MUST NOT** split, combine, or mutate object payloads, preserving end-to-end encryption and signatures.

### IETF Working Group Status (Verified, Nov 2026)

There is **no finalized MoQ RFC yet** (realistic RFC target: **2027**); all seven WG documents remain Internet-Drafts ([MoQ Draft-23 Analysis](https://www.forasoft.com/learn/video-streaming/articles-streaming/media-over-quic-moq)):

- `draft-ietf-moq-transport-23` (2 Nov 2026; IESG submission milestone 31 Dec 2026; no WGLC yet) — core pub/sub transport over QUIC & WebTransport.
- `draft-ietf-moq-loc-05` (2 Nov 2026; milestone Mar 2027) — Low Overhead Media Container (LOC) for non-CMAF payloads.
- `draft-ietf-moq-c4m-02` (2 Nov 2026) — Authorization using Common Access Tokens (CAT).
- `draft-ietf-moq-msf-02` / `cmsf-01` (Nov 2026) — Generalized MoQ Streaming Format & CMAF binding.
- `draft-ietf-moq-secure-objects` — End-to-end object encryption independent of hop-by-hop QUIC TLS so untrusted CDN relays cannot decrypt payloads (no production deployments yet).
- Adjacent experimentation: `draft-a2a-moqt-transport` explores MOQT as a transport for AI Agent-to-Agent pub/sub communication ([MoQ Wiki](https://community.tagvs.com/contentview/Wiki/2447376457)).

## 3. Production Deployments & Interop Reality (2026)

- **Cloudflare MoQ Relay Network (Verified):** Launched across **330+ cities** (initial rollout Aug 2025; self-serve relay API free beta July 2026). As of Nov 15, 2026, Cloudflare's relay documentation recommends **`draft-18`** for new deployments while maintaining `draft-16` and `draft-14` for existing clients ([MoQ Draft-23 Analysis](https://www.forasoft.com/learn/video-streaming/articles-streaming/media-over-quic-moq)).
- **Meta Instagram Live (Verified):** Deployed MoQ ingest from iOS and Android apps in **October 2026** using `mvfst` and `moxygen`, translating to Meta's internal RUSH format at edge endpoints; MoQ playback is a subsequent phase.
- **Two-Dialect Fragmentation Hazard:** Open-source `moq.dev` libraries default to **`moq-lite`** (a simplified subset) and fall back to IETF drafts 14–18 (with draft-23 opt-in added Nov 2026). As of June 2026, Cloudflare's relays did **not** interoperate with `moq.dev` relay clusters. _Rule:_ Never assume wire interop across MoQ implementations—pin exact draft versions and test publisher/relay/subscriber triplets end-to-end.

## 4. Design Trade-Offs & Failure Modes

| Dimension                      | MoQ (`moq-transport`)                                                | LL-HLS / DASH                                      | WebRTC SFU                                    |
| ------------------------------ | -------------------------------------------------------------------- | -------------------------------------------------- | --------------------------------------------- |
| **Target Use Case**            | Sub-second 1-to-many live fan-out & pub/sub tracks                   | Massive-scale broadcast (2–6 s latency acceptable) | Ultra-low-latency 2-way interactive calls     |
| **CDN / Relay Economics**      | Single upstream ingest per relay; cacheable Group/Object fan-out     | Standard HTTP CDN caching                          | Per-viewer DTLS/SRTP/ICE session state on SFU |
| **Browser Transport**          | WebTransport (Baseline Newly Available Mar 2026 via Safari/iOS 26.4) | Universal HTTP/2 + MSE                             | Universal WebRTC                              |
| **Wire Stability (Late 2026)** | **Moving target** (`draft-14`..`23` + `moq-lite` split)              | Frozen RFC / industry standard                     | Frozen W3C/IETF standard                      |

- **Failure Modes:** (1) Draft-version mismatch causing immediate `SETUP` rejection; (2) UDP-443 blocking stalling WebTransport (requiring LL-HLS or WebSocket fallback); (3) Relay memory pressure if publishers emit excessively large Groups without timely cache eviction.

## 5. Concrete Relevance to `developing-today/code`

- **ROC Arcade Spectator Feeds & LAN-to-Discord Live Streaming:** MoQ over **Cloudflare's 330+ city relay network** (`draft-18`) is a direct upgrade path over Cloudflare HLS when sub-second spectator latency for 50+ concurrent viewers matters—with WebTransport now supported in Safari/iOS 26.4+, Chrome, and Firefox. Keep LL-HLS as the universal fallback until `moq-transport` reaches RFC and `moq-lite` vs. IETF draft-23 converges.
- **Deterministic Replay & Live State Tracks (`#28444`):** Mapping `id.run/v1` keyframe checkpoints to MoQ **Groups** and per-tick input deltas to MoQ **Objects** lets late-joining spectators subscribe at the latest Group boundary with zero custom SFU state.

## 6. Primary Citations & Links

- IETF `draft-ietf-moq-transport-13`: https://datatracker.ietf.org/doc/draft-ietf-moq-transport/13/
- Media over QUIC (MoQ) Explained: Relays & Draft-23 Status (Nov 2026): https://www.forasoft.com/learn/video-streaming/articles-streaming/media-over-quic-moq
- MoQ / MoQT Technical Overview (April 2026): https://community.tagvs.com/contentview/Wiki/2447376457
