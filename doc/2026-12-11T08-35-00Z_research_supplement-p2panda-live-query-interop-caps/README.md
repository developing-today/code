# Supplement — p2panda Operation-Based Replication, Live-Query Resync Boundaries, and Interoperability Capabilities for Non-ID Systems

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track C record, §1.2, §3.1–3.2, §4 (`#21460`, `IDEA-0010`, `IDEA-0452`) — [`doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md)
- **Cells covered:** `C7`–`C9` (batch `21513-b8`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or repository URL (all URLs in §7 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track C designs ID's graph access layer around three pillars: live incremental query subscriptions (`GraphSub`, §1.2 — whose first slice landed under `#21460`), a layered OCAP/sync stack combining `p2panda`, `Willow`, and `Spritely` (§3), and interoperability capabilities so non-ID REST agents, ActivityPub servers, and plain browsers can participate safely (§4).

A term census of the frozen Track C record (`2026-12-11`) identifies three concrete gaps: `re-sync` appears **0** times (leaving SSE ring-buffer overrun recovery underspecified), `bamboo` appears **0** times (missing the architectural lesson of why `p2panda` moved from monolithic Bamboo logs to modular `p2panda-core` headers/bodies), and `GNAP` (RFC 9635, published 2024) appears **0** times despite being the IETF's modern capability-grant protocol for non-OAuth2 REST agents.

## 2. p2panda — modular operation logs and selective deletion

### History and purpose

**p2panda** (sources S1–S3) is a local-first, peer-to-peer protocol stack written in Rust for offline-capable collaborative applications. Earlier versions coupled replication tightly to the Bamboo append-only log format and a GraphQL node (`aquadoggo`); the modern `p2panda` workspace decomposed into small, composable crates (`p2panda-core`, `p2panda-store`, `p2panda-sync`, `p2panda-net`, `p2panda-auth`) centered on a minimal signed `Header` + optional `Body` `Operation` primitive (source S3).

### Extracted useful ideas and learnings

- **Separating signed `Header` from `Body` enables verified pruning without breaking hash chains.** In `p2panda-core`, an `Operation` signs a `Header` (public key, seq_num, backlink, payload_hash, payload_size, custom extensions) while keeping the `Body` detachable (source S3). Peers can verify log integrity and causal order even after pruning sensitive or expired payloads — directly addressing the retention/redaction tension noted across Track B §5 and Track C §3.
- **Pluggable extensions over fixed schemas.** `p2panda-core` lets applications attach typed extension traits (`LogId`, `PruneFlag`, custom capability tags) to headers without forking the core log verifier. ID's `id-events` / `id-sync` layer can adopt the same clean separation between transport-agnostic signed envelopes and domain-specific payload codecs.

### Mistakes and failure modes

- **Monolithic stack coupling slowed early adoption.** p2panda's own rewrite away from a single GraphQL-coupled daemon toward composable crates (`p2panda-core` + `p2panda-sync`) is direct empirical evidence that sync/log verification must stay decoupled from query surfaces (validating Track C §2.1's `GraphQueryIR` separation).
- **Multi-log causal ordering still requires explicit conflict policy.** Having one log per `(author, log_id)` prevents single-device forks, but concurrent edits across peers still require CRDT or deterministic merge semantics at the application layer.

## 3. Live query subscriptions (`GraphSub`) and SSE resync boundaries

### Mechanism and deployed standard

Track C §1.2 specifies incremental deltas over Server-Sent Events (SSE) and WebSockets (`SSE` appears 31 times; first slice landed in `#21460`). Under the WHATWG Server-Sent Events specification (source S4), a reconnecting client automatically sends the `Last-Event-ID` HTTP header so the server can resume the stream from the last acknowledged event.

### Mistakes and failure modes

- **Ring-buffer eviction without a resync sentinel.** When a client disconnects longer than the server's delta-buffer retention window (or when a capability revocation invalidates an entire subgraph slice), the server can no longer emit an incremental delta from `Last-Event-ID`. If the server silently drops missed events, the client's local view drifts permanently.
- **Required contract for `GraphSub`:** Whenever `Last-Event-ID` is older than the retention horizon — or when the caller's effective capability mask shrinks — the server MUST emit an explicit `event: resync_required` control frame carrying a fresh snapshot cursor (and `retry:` backoff hint) so the client re-hydrates cleanly instead of applying deltas on a stale base.

## 4. Interoperability capabilities for non-ID systems (ActivityPub, RFC 9421, GNAP)

### Standards and learnings

- **W3C ActivityPub (source S5)** federates social objects via JSON-LD `inbox`/`outbox` HTTP POSTs, relying on HTTP request signing for server-to-server attribution.
- **RFC 9421 — HTTP Message Signatures (source S6)** standardizes cryptographic signing of specific HTTP headers and derived components (`@method`, `@target-uri`, `content-digest`), replacing the ad-hoc draft-cavage signatures that plagued early ActivityPub interoperability. Track C §4 already cites RFC 9421 (16 occurrences).
- **RFC 9635 — Grant Negotiation and Authorization Protocol (GNAP) (source S7)**, published by the IETF in 2024, replaces OAuth 2.0's bearer-token/redirect rigidity with explicit key-bound grant negotiation, fine-grained access descriptors, and interactive/non-interactive continuation — making it a near-exact match for Track C §4.1's REST-only agent gateway and §4.3's plain-browser bridge!

### Mistakes and failure modes

- **ActivityPub's missing object-capability attenuation.** ActivityPub relies on coarse `to`/`cc` audience lists and server-level trust rather than attenuated capabilities; forwarding a private post or bridging a group thread routinely leaks membership or breaks verification when an origin server goes offline. ID's ActivityPub bridge (§4.2) must treat remote Fediverse actors as strictly attenuated, non-delegating capability principals with explicit expiry.
- **Bearer-token leakage in plain-browser bridges.** Passing raw unattenuated bearer tokens to non-ID REST agents invites replay. Binding gateway tokens to client keys via RFC 9421 HTTP Message Signatures + RFC 9635 GNAP access descriptors confines stolen tokens to the originating keypair and declared resource scope.

## 5. Extracted ideas — mapping to ID

| Precedent mechanism                                   | Track C counterpart                      | Verdict for ID                                                                     |
| ----------------------------------------------------- | ---------------------------------------- | ---------------------------------------------------------------------------------- |
| `p2panda-core` detached `Header`/`Body` + `PruneFlag` | §3.1–3.2 log & sync spine                | **Steal** detachable bodies so verified pruning works without breaking hash chains |
| WHATWG SSE `Last-Event-ID` + `resync_required`        | §1.2 `GraphSub` (`#21460`)               | **Steal** explicit `resync_required` sentinel on buffer eviction or cap shrinkage  |
| RFC 9421 HTTP Message Signatures                      | §4.1–4.2 REST & ActivityPub bridges      | **Steal** (already selected) — enforce `content-digest` coverage on mutations      |
| RFC 9635 (GNAP) key-bound grant negotiation           | §4.1 & §4.3 non-ID agent/browser gateway | **Adapt** as the external REST/browser capability-grant handshake                  |
| ActivityPub coarse audience lists                     | §4.2 Fediverse bridge                    | **Avoid** trusting remote `to`/`cc` for authz; enforce local attenuated caps       |

## 6. Annotations on the frozen Track C record

- **Annotation C7 (Track C §3.1 — `p2panda` modular architecture and detachable-body pruning):** Track C §3.1 treats `p2panda` primarily as a sync/replication layer without documenting its move from legacy Bamboo logs (`bamboo` = 0 occurrences) to `p2panda-core`'s detached `Header`/`Body` `Operation` model. That separation is directly reusable for ID's retention/pruning gap identified in PR #21534.
- **Annotation C8 (Track C §1.2 — Missing SSE `Last-Event-ID` resync-boundary contract):** `re-sync` appears **0** times in Track C despite 31 SSE references. As `#21460` (`GraphSub`) matures, the wire contract should specify an explicit `resync_required` control event whenever `Last-Event-ID` falls outside the delta ring buffer or a live capability revocation shrinks the subscriber's visible subgraph.
- **Annotation C9 (Track C §4.1 & §4.3 — Missing RFC 9635 GNAP precedent for non-ID gateways):** `GNAP` appears **0** times in Track C. For REST-only agents and plain web browsers that cannot speak OCapN/CapTP, RFC 9635 (GNAP) paired with RFC 9421 key-bound signatures provides a standardized, non-bearer capability-negotiation flow instead of inventing a bespoke REST token protocol.

## 7. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** p2panda protocol overview: <https://p2panda.org/>
- **S2.** p2panda Rust workspace repository (`p2panda-core`, `p2panda-sync`, `p2panda-net`, `p2panda-auth`): <https://github.com/p2panda/p2panda>
- **S3.** `p2panda-core` crate API documentation (`Header`, `Body`, `Operation`, extensions): <https://docs.rs/p2panda-core/latest/p2panda_core/>
- **S4.** WHATWG HTML Standard — Server-Sent Events (`Last-Event-ID`, `retry:`): <https://html.spec.whatwg.org/multipage/server-sent-events.html>
- **S5.** W3C ActivityPub Recommendation: <https://www.w3.org/TR/activitypub/>
- **S6.** IETF RFC 9421 — HTTP Message Signatures: <https://www.rfc-editor.org/info/rfc9421/>
- **S7.** IETF RFC 9635 — Grant Negotiation and Authorization Protocol (GNAP): <https://www.rfc-editor.org/info/rfc9635/>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md` (§1.2, §3.1–3.2, §4).
  | Precedent mechanism | Track C counterpart | Verdict for ID |
  | --- | --- | --- |
  | `p2panda-core` detached `Header`/`Body` + `PruneFlag` | §3.1–3.2 log & sync spine | **Steal** detachable bodies so verified pruning works without breaking hash chains |
  | WHATWG SSE `Last-Event-ID` + `resync_required` | §1.2 `GraphSub` (`#21460`) | **Steal** explicit `resync_required` sentinel on buffer eviction or cap shrinkage |
  | RFC 9421 HTTP Message Signatures | §4.1–4.2 REST & ActivityPub bridges | **Steal** (already selected) — enforce `content-digest` coverage on mutations |
  | RFC 9635 (GNAP) key-bound grant negotiation | §4.1 & §4.3 non-ID agent/browser gateway | **Adapt** as the external REST/browser capability-grant handshake |
  | ActivityPub coarse audience lists | §4.2 Fediverse bridge | **Avoid** trusting remote `to`/`cc` for authz; enforce local attenuated caps |
