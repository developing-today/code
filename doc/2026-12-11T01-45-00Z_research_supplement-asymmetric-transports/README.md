# Supplement — Asymmetric & Store-and-Forward Transport Precedents: ActivityPub, ATProto, Tor v3, and Veilid in Production

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under the no-compile handoff epic `developing-today/code#20785`)
- **Annotates:** Track E record, §2 "Asymmetric & Mixed Transport Paths: Long-Tail Matrix & Wire-Invariant Semantics" — [`doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`](../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified URL (all URLs in §6 verified HTTP 200 on `2026-12-11`); inference and design projections are marked explicitly. This supplement **adds** documentation only: it edits no frozen track record, changes no inventory status, and closes nothing.

## 1. Why this supplement exists

Track E §2.1 catalogs 19 carrier families with verified frame limits, reliability semantics, and `ID-ENV/1` wire-invariance proofs. What a single matrix row cannot capture is **how these protocols fail once deployed at real user scale** — specifically the amplification, bandwidth, identity-portability, and route-churn bugs that forced ActivityPub, ATProto, Tor, and Veilid to grow defensive layers after launch. Because ID intends to bridge or run over these exact carriers while upholding both Track H's local-first laptop shape and 1,000-user community hubs, those post-launch scars are load-bearing design inputs. This supplement extracts those lessons and records three annotations (E1–E3) on Track E.

## 2. Extracted useful ideas, history, and purpose

### 2.1 ActivityPub & ActivityStreams 2.0 (W3C Recommendation, 2018)

**History and purpose.** W3C standardized ActivityPub (S1) over ActivityStreams 2.0 JSON-LD (S2) to federate social actors via HTTP POST delivery to actor `inbox` endpoints and shared-server `sharedInbox` endpoints (S1). It succeeded in powering the largest open federated social web (Mastodon, Pleroma, Misskey, PeerTube, Lemmy).

**Useful ideas:**

- **Store-and-forward HTTP inbox delivery** with exponential retry decouples sender availability from receiver availability (S1).
- **`sharedInbox` server-level fan-out reduction** lets a sender deliver one POST per remote domain rather than one POST per follower on that domain (S1 §7.1.3).

### 2.2 ATProto (Bluesky Authenticated Transfer Protocol, 2022–present)

**History and purpose.** ATProto (S4) was designed explicitly to fix ActivityPub's server-bound identity and fan-out limitations by separating **Personal Data Servers (PDS)** (hosting user-signed Merkle Search Tree repositories, S5), **Relays** (aggregating the global event stream, S7), and **AppViews** (stateless/derived read indexes) (S4).

**Useful ideas:**

- **Self-Authenticating Signed Repositories (MST + CAR, S5):** Every user's repository is a signed Merkle Search Tree whose commits are verifiable independently of the server that delivered them — enabling account migration between PDS hosts without breaking identity or history (S4, S5).
- **Decentralized Identifiers (`did:plc` and `did:web`, S6):** Separating mutable human handles (DNS) from persistent cryptographic DIDs decouples handle changes from key/graph identity (S6).
- **Filtered Consumer Streams (`Jetstream`, S8):** Bluesky built Jetstream — a lightweight JSON WebSocket stream that strips raw MST/CAR verification blocks and filters by collection/DID — specifically so small apps and bots could consume live events at a fraction of the bandwidth of the full `subscribeRepos` CAR firehose (S8).

### 2.3 Tor Onion Services v3 & Veilid

**History and purpose.** Tor Onion Services v3 (S9) provide bidirectional, NAT-traversing, metadata-resistant TCP streams bound directly to 56-character base32 Ed25519 `.onion` public keys over 6-hop rendezvous circuits (S9). Veilid (S11, S12) is a Rust-native P2P application framework combining a Kademlia-like DHT with private onion-routed `AppMessage`/`AppCall` messaging capped at `32,768 B` per message (S11, S12).

**Useful ideas:**

- **Self-Authenticating Network Addresses:** Tor v3 `.onion` addresses embed the Ed25519 public key directly in the address (S9), eliminating external CA/DNS trust for rendezvous identity.
- **Adaptive Proof-of-Work DoS Defense (Tor Proposal 327, S10):** When an Onion Service's introduction points are flooded, Tor dynamically raises an Equi-X proof-of-work effort puzzle inside the descriptor so legitimate clients still get through while botnet floods stall (S10).

## 3. Mistakes, failure modes, and operational limits

1. **ActivityPub HTTP-Signature Key-Fetch Amplification & Fan-Out Storms:** Because ActivityPub (S1) did not mandate a single cryptographic message-signature standard (implementations converged ad-hoc on draft HTTP Signatures before RFC 9421, S3), receiving an activity from a new actor forces the receiver to HTTP GET the sender's actor document to fetch its public key. A popular post or spoofed burst triggers massive **key-fetch amplification** and `sharedInbox` delivery queues that regularly overwhelm small instances.
2. **ActivityPub JSON-LD Parser Differentials & Delete/Tombstone Drift:** Many deployed ActivityPub servers parse ActivityStreams as plain JSON rather than running full JSON-LD expansion (S2), creating subtle interoperability and signature-verification bugs when `@context` aliases vary. Likewise, `Delete` activities are best-effort push messages: offline servers miss deletes permanently, leaving ghost posts and broken reply threads across the federation.
3. **ATProto Firehose Bandwidth & `did:plc` Governance Trade-Offs:** While ATProto's signed MST repos (S5) make data portable, ingesting the full raw `subscribeRepos` CAR firehose (S7) demands sustained multi-megabyte/sec bandwidth and CPU — pricing out hobbyist/local-first laptops unless they trust an upstream **Jetstream** filter (S8) (which sacrifices end-to-end MST proof verification on the wire!). Meanwhile, `did:plc` relies on a centralized directory server for key-rotation history, while `did:web` inherits DNS/domain-expiry hijacking risk (S6).
4. **Tor v3 6-Hop Latency & Circuit Churn:** Establishing a fresh Tor v3 rendezvous circuit takes multiple seconds and suffers frequent circuit churn under congestion (S9); chatty request-response protocols collapse over Tor unless they pipeline calls (Track C §3) and resume cleanly by sequence cursor.
5. **Veilid Private-Route Expiry & Small-MTU Overhead:** Veilid private routes expire and must be re-allocated and re-published via the DHT (S12); combined with the `32,768 B` `AppMessage`/`AppCall` ceiling, bulk graph sync requires chunking (`#5810`), reassembly timeouts, and explicit route-refresh handshakes.

## 4. Potential use and concrete consequences for the ID stack

1. **Never Require Remote HTTP Key-Fetches to Verify `ID-ENV/1`:** Unlike ActivityPub's actor-document key fetch, `ID-ENV/1` (Track E §2.3) MUST carry the sender's Ed25519 `issuer_pubkey` and self-contained `CapabilityChainV1` inline (or resolve strictly from local replicated `p2panda`/Willow state) so incoming envelopes NEVER trigger outbound HTTP fetches on untrusted input — neutralizing ActivityPub's key-fetch amplification class entirely.
2. **Enforce Strict RFC 9421 Over Canonical Bytes — Zero JSON-LD Expansion:** On HTTP/REST bridges (Track E §1.3 & §2.1 row 6), verify signatures strictly over deterministic `#5808` postcard bytes or RFC 9421 HTTP Message Signatures (S3) covering `Content-Digest`; never re-canonicalize untrusted JSON-LD before verifying a signature.
3. **Design ID's Sync Feeds to Support _Verified_ Filtered Subscriptions (Not Just Unverified Jetstream):** ATProto's Jetstream lesson (S8) shows why local-first clients cannot drink a global firehose. ID's `GraphSub` / Willow 3D-RBSR (Track C §2–§3) should provide **server-filtered, capability-scoped streams that still carry original author Ed25519 signatures and minimal Merkle/journal proofs** — giving Jetstream's low bandwidth _without_ surrendering end-to-end cryptographic verification!
4. **Add Adaptive PoW / Token-Bucket Admission on Public Rendezvous Endpoints:** Borrow Tor Proposal 327's adaptive proof-of-work concept (S10) for public ID hub introduction/invite-redemption endpoints (`id-sync/src/relay_gate.rs`) so unauthenticated floods degrade smoothly under load without locking out legitimate friends.
5. **Treat Deletes as Replicated Tombstones / Prefix-Pruning State, Not Fire-and-Forget Push:** ActivityPub's missed-delete drift confirms why ID's sync must carry revocations and deletions inside the replicated state/journal frontier (Track B §5 / Track C §3.2 prefix pruning) rather than best-effort one-shot HTTP POSTs.

## 5. Annotations on Track E

- **E1 — Track E §2.1 row 6 (ActivityPub) omits HTTP-Signature key-fetch amplification and JSON-LD parser differentials.** Track E §2.1 correctly marks ActivityPub as `proxy` unless carrying an inner `ID-ENV/1` attachment, but any ActivityPub bridge worker needs explicit rate-limited/cached actor-key resolution and strict refusal to trust JSON-LD re-serialization for `ID-ENV/1` signatures.
- **E2 — Track E §2.1 row 7 (ATProto) lists Jetstream alongside Firehose without noting the verification trade-off.** Jetstream (S8) strips raw MST/CAR cryptographic blocks to save bandwidth — meaning a Jetstream consumer trusts the Jetstream operator, whereas raw `subscribeRepos` (S7) is self-verifying. Track E §2.1 should distinguish `ATProto Firehose (self-verifying CAR)` from `ATProto Jetstream (proxy-trusted JSON)` under its own `#13929` transport-vs-proxy rule!
- **E3 — Track E §2.1 row 3 (Tor v3) omits Tor Proposal 327 adaptive PoW and introduction-point DoS resilience.** For public ID hubs reachable over `.onion`, Prop#327 (S10) is a deployed, spec'd defense directly relevant to ID's admission-gate flood posture.

## 6. Sources (all live-verified HTTP 200 on `2026-12-11`)

- S1 — W3C Recommendation, _ActivityPub_ (inbox/sharedInbox delivery, client-to-server & server-to-server federation): https://www.w3.org/TR/activitypub/
- S2 — W3C Recommendation, _Activity Streams 2.0 Core_ (JSON-LD data model & `@context`): https://www.w3.org/TR/activitystreams-core/
- S3 — IETF RFC 9421, _HTTP Message Signatures_ (standardized replacement for legacy draft HTTP signatures): https://www.rfc-editor.org/rfc/rfc9421.html
- S4 — Bluesky ATProto Specification Overview (PDS / Relay / AppView architecture): https://atproto.com/specs/atp
- S5 — ATProto Repository Specification (signed Merkle Search Tree / MST & CAR blocks): https://atproto.com/specs/repository
- S6 — ATProto DID Specification (`did:plc` and `did:web` trade-offs and portability): https://atproto.com/specs/did
- S7 — ATProto Sync Specification (`subscribeRepos` firehose & cursor replay): https://atproto.com/specs/sync
- S8 — Bluesky Jetstream repository (lightweight JSON event stream filtering raw CAR firehose): https://github.com/bluesky-social/jetstream
- S9 — Tor Project, _Tor Rendezvous Specification — Version 3_ (6-hop rendezvous, Ed25519 `.onion` addressing): https://spec.torproject.org/rend-spec/index.html
- S10 — Tor Project, _Proposal 327: A First Take at PoW Over Introduction Circuits_ (adaptive Equi-X PoW DoS defense): https://spec.torproject.org/proposals/327-pow-over-intro.html
- S11 — Veilid project site (P2P application framework overview): https://veilid.com/
- S12 — Veilid core repository (`veilid/veilid`, DHT & private routes): https://gitlab.com/veilid/veilid
- Internal — Track E record §2 (annotated text, frozen 2026-12-02): [`../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`](../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md)
