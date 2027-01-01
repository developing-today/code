# Spritely Goblins v0.18–v0.19.0 & OCapN (2025–Dec 2026): Stateless E2EE Noise XK Relays, Sleepy Actors, Hoot 0.10.0 Scheme-to-Wasm, OCap+CRDT Composition, and vs. Cap'n Proto, Cap'n Web, and UCAN for `id` and `fleet`

- **Catalog Lane**: `decentralization-and-protocols` (Research Library Lane 2)
- **Last Verified**: `2026-12-30`
- **Primary Upstream**: [Spritely Goblins v0.19.0 Announcement](https://spritely.institute/news/spritely-goblins-v0-19-0-end-to-end-encrypted-relays.html) | [End-to-End Encrypted Relays for OCapN](https://spritely.institute/news/end-to-end-encrypted-relays-for-ocapn.html) | [Spritely Goblins v0.18.0: Sleepy Actors](https://spritely.institute/news/spritely-goblins-v0-18-0-sleepy-actors.html) | [Hoot 0.10.0 Release](https://spritely.institute/news/hoot-0-10-0-released.html) | [OCapN Spec Tracker (`ocapn/ocapn`)](https://github.com/ocapn/ocapn/issues)
- **License**: Apache-2.0 (Spritely Goblins & Hoot; open-access papers under free cultural licenses)
- **Linked Issue**: `Refs #20785`

---

## 1. Executive Summary & Architectural Thesis

The **Spritely Institute** builds a layered, object-capability (OCap) decentralized computing stack rooted in the E programming language and Mark Miller's CapTP (Capability Transport Protocol): **Goblins** (transactional, distributed actor runtime in Guile Scheme), **OCapN** (Object Capability Network protocol suite: CapTP + Syrup canonical serialization + pluggable Netlayers), and **Hoot** (a Scheme-to-WebAssembly compiler backend for Guile).

Between late 2025 and December 2026, four verified milestones moved Spritely from academic prototype toward deployable peer-to-peer infrastructure—while exposing candid pre-1.0 boundaries:

1. **Stateless, federated E2EE OCapN relays with Noise XK (`Goblins v0.19.0`, `2026-12-22`)**: Goblins retired its legacy `prelay` module (1,065 days after `v0.12.0`), introduced a from-scratch **`guile-noise`** library implementing 12 fundamental Noise patterns (validated against official Noise test vectors on both the Guile VM and Hoot Wasm), and shipped composable **`^noise-netlayer`** + **`goblins relay`** CLI over WebSocket and Tor Onion netlayers ([v0.19.0 Announcement](https://spritely.institute/news/spritely-goblins-v0-19-0-end-to-end-encrypted-relays.html), [E2EE Relays Design](https://spritely.institute/news/end-to-end-encrypted-relays-for-ocapn.html)).
2. **Actor suspension/persistence ("Sleepy Actors", `Goblins v0.18.0`, `2026-04-21`)**: Building on `v0.13.0` persistence, `v0.18.0` added an optional caching layer with pluggable "sleep strategies" that evict idle actors to disk and transparently rehydrate them on incoming messages, alongside a fix for a WebSocket netlayer designator signing-oracle vulnerability ([v0.18.0 Announcement](https://spritely.institute/news/spritely-goblins-v0-18-0-sleepy-actors.html)).
3. **Browser Wasm reach via Hoot `0.10.0` (`2026-10-28`) & OCap+CRDT composition (`2025-11-24`)**: Hoot `0.10.0` expanded R6RS/SRFI coverage and HTML5/Wasm tooling without requiring Guix to build from source, while Spritely's **Brassica Chat** prototype demonstrated composing online actor OCaps (`Goblins`) with offline CRDTs and ZCAP-LD-inspired certificate chains inside a Hoot-compiled browser Wasm bundle ([Hoot 0.10.0](https://spritely.institute/news/hoot-0-10-0-released.html), [OCap + CRDTs](https://spritely.institute/news/composing-capability-security-and-conflict-free-replicated-data-types.html)).
4. **Pre-1.0 protocol churn & explicit alpha caveats**: OCapN (`ocapn/ocapn`) is still converging on its _"First working drafts"_ / _"First consensus draft"_ milestone (`#272`, `#307`), with breaking wire updates in both `v0.18.0` and `v0.19.0`, temporarily broken Guile-to-Racket Goblins interop, a breaking Onion v0→v1 `.onion` address regeneration on upgrade, and documented 3-/4-party handoff failures (`#1015`) in `v0.19.0` ([v0.19.0 Analysis](https://innovative-production.jp/en/news/spritely-goblins-v0-19-0-noise-xk-e2ee-ocapn-relays-2026)).

For **`developing-today/code`** (`id`, `fleet`, `launchpad`): Do **not** adopt Guile/Goblins as a production runtime for Rust/Roc/TypeScript services—our existing **Cap'n Proto / Cap'n Web** (for online promise-pipelined OCap RPC) and **UCAN 1.0 / Meadowcap / Keyhive** (for offline-verifiable capability delegation over Iroh/Willow) fit our Rust/Wasm/Cloudflare toolchain directly. Instead, mine Spritely's **stateless Noise XK relay architecture**, **OCap + ZCAP + CRDT separation of online vs. offline authority**, and **sleepy-actor persistence patterns** as design references for `id` relays and `launchpad` Durable Objects.

---

## 2. Verified Release & Spec Timeline (2025–Dec 2026)

| Date               | Milestone                                    | Verified Technical Highlights                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| :----------------- | :------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`2025-10-16`**   | **Goblins `v0.17.0`**                        | Incremental persistence and OCapN stabilization ahead of CRDT/relay prototypes ([Spritely Forum](https://community.spritely.institute/c/architecture/goblins/48)).                                                                                                                                                                                                                                                                                                        |
| **`2025-11-18`**   | **GoblinShare demo**                         | Peer-to-peer file sharing using Guile port of Magenc + Goblins over Tor Onion netlayer ([Spritely News](https://spritely.institute/news/)).                                                                                                                                                                                                                                                                                                                               |
| **`2025-11-24`**   | **Brassica Chat (OCap + CRDT + ZCAP)**       | 4-layer prototype compiled to Wasm via Hoot: OCaps (online access) + Actors (online async) + CRDTs (offline eventual consistency) + ZCAP-LD-inspired signed certificate chains (offline attenuation) ([Spritely Blog](https://spritely.institute/news/composing-capability-security-and-conflict-free-replicated-data-types.html)).                                                                                                                                       |
| **`2026-01-06`**   | **Mandy (ActivityPub on Goblins)**           | Exploring ActivityPub federation layered over Goblins actors and capability security ([Spritely News](https://spritely.institute/news/)).                                                                                                                                                                                                                                                                                                                                 |
| **`2026-04-21`**   | **Goblins `v0.18.0` ("Sleepy Actors")**      | Optional actor caching/eviction layer with customizable sleep strategies; multi-vat restore GC race fix; **WebSocket netlayer designator signing-oracle vulnerability fix**; breaking OCapN protocol version bump ([v0.18.0 Release](https://spritely.institute/news/spritely-goblins-v0-18-0-sleepy-actors.html)).                                                                                                                                                       |
| **`2026-06`–`12`** | **OCapN Working Draft Push (`ocapn/ocapn`)** | Active spec convergence on _"First consensus draft"_ (`#272`), concrete encoding consensus (`#275`), peer authentication (`#255`, `#278`), crypto suite separation (`#292`), maps/sets data model (`#283`), and _"First working drafts"_ wrap-up (`#307`) ([OCapN Issues](https://github.com/ocapn/ocapn/issues)).                                                                                                                                                        |
| **`2026-10-15`**   | **E2EE Relays for OCapN design**             | Published stateless, federated Noise XK relay architecture (`Controller` + `Endpoint` + `rarelay`/`rbrelay` actors) and `guile-noise` ([Spritely Design Post](https://spritely.institute/news/end-to-end-encrypted-relays-for-ocapn.html)).                                                                                                                                                                                                                               |
| **`2026-10-28`**   | **Hoot `0.10.0`**                            | Scheme-to-Wasm compiler for Guile: expanded R6RS `(rnrs ...)` modules, SRFI-13/60 partial support, runtime module registry fixes, and non-Guix source build docs ([Hoot 0.10.0](https://spritely.institute/news/hoot-0-10-0-released.html)).                                                                                                                                                                                                                              |
| **`2026-12-22`**   | **Goblins `v0.19.0`**                        | Retires `prelay`; ships alpha stateless E2EE OCapN relays via `guile-noise` + `goblins relay` CLI (WebSocket & Tor netlayers); restores `op:deliver-only` (`<-np`); adds `crypto-version` to `op:start-session` and `listen-mode` to `op:deliver`/`op:listen`; fixes CapTP promise-chaining fulfillment; rewrites Onion netlayer v0→v1 with GnuTLS keygen ([v0.19.0 Release](https://spritely.institute/news/spritely-goblins-v0-19-0-end-to-end-encrypted-relays.html)). |

---

## 3. Deep Technical Architecture

### 3.1 Vat-Based Transactional Actors, CapTP & Promise Pipelining

Goblins implements a communicating event-loop (**vat**) actor model:

- **Synchronous turns & transactional rollback**: Synchronous calls (`$`) within a single vat execute inside a transactional heap (`actormap`). If an uncaught exception occurs mid-turn, all state mutations in that turn roll back atomically—eliminating partial state corruption without distributed locks.
- **Asynchronous messaging & promise pipelining (`<-`, `<-np`)**: Cross-vat and cross-machine invocations return promises that can be pipelined immediately (sending messages to the _eventual result_ of an unresolved promise before the first round-trip finishes). `v0.19.0` restored `op:deliver-only` (`<-np`) for fire-and-forget messages that do not allocate a return promise, fixed promise-chaining resolution over CapTP, and added `listen-mode` (`shortening` vs. `shortening + settling`) to `op:deliver` and `op:listen` ([v0.19.0 Release](https://spritely.institute/news/spritely-goblins-v0-19-0-end-to-end-encrypted-relays.html)).
- **Sleepy Actors (`v0.18.0`)**: Rather than pinning every persisted actor in RAM, vats can evict idle actors to storage using a pluggable sleep strategy and transparently rehydrate them on the next message—conceptually similar to Cloudflare Durable Objects hibernation, but scoped to fine-grained actors inside a Guile vat.

### 3.2 Stateless Federated E2EE OCapN Relays (`guile-noise` + Noise XK)

Direct P2P connectivity fails behind residential NATs/CGNAT and inside browser Wasm sandboxes. Spritely explicitly rejected ActivityPub/email-style stateful federation (where servers store user data and become moderation/privacy chokepoints) in favor of **stateless, federated, E2EE relays**:

- **Why Noise XK**: An **OCapN Locator** already encodes a peer's self-authenticating `Designator` (static public key) and `Transport` symbol. Noise **XK** (`1.5 RTT`, 3 handshake messages, 3 DH operations) matches this exact trust model: the initiator already knows the responder's static public key from the sturdyref locator, achieves mutual authentication and perfect forward secrecy, and hides the initiator's static key from passive observers and intermediate relays ([E2EE Relays Post](https://spritely.institute/news/end-to-end-encrypted-relays-for-ocapn.html), [v0.19.0 Analysis](https://innovative-production.jp/en/news/spritely-goblins-v0-19-0-noise-xk-e2ee-ocapn-relays-2026)).
- **Higher-order netlayer composition**: `guile-noise` (an optional build dependency implementing 12 fundamental Noise patterns, tested against official Noise vectors on both Guile VM and Hoot Wasm) wraps _any_ underlying transport netlayer via `^noise-netlayer`.
- **Two-relay federated routing**: Each relay exposes two actors: a private **`Controller`** (used by a client to register its `a-incoming` listener and open outbound connections) and a public **`Endpoint`** (embedded in the peer's sturdyref locator). When Peer A enlivens a sturdyref for Peer B, Peer A's relay spawns `rarelay`, connects to Peer B's relay `Endpoint` (which spawns `rbrelay`), and bridges opaque Noise XK ciphertext between `adeliver` and `bdeliver`. Neither relay stores user state or sees plaintext CapTP frames, allowing operators to run relays on minimal VPSes or Tor Onion services (`goblins relay`).

### 3.3 Composing Online OCaps with Offline CRDTs & ZCAPs (Brassica Chat)

A classic limitation of pure CapTP/OCapN is that **object capabilities are inherently online**: holding a live reference grants authority while connected, but cannot validate mutations authored while partitioned or offline. Spritely's **Brassica Chat** (`2025-11-24`) maps a clean 4-layer decomposition ([OCap + CRDTs](https://spritely.institute/news/composing-capability-security-and-conflict-free-replicated-data-types.html)):

1. **Object capabilities (Goblins)**: Online access control via reference passing.
2. **Actors (Goblins)**: Online asynchronous messaging (including CRDT state encapsulated as actors).
3. **CRDTs**: Eventually consistent offline state convergence (messages, profiles, and a **certificates CRDT** replicating issued capabilities).
4. **Authorization capabilities (ZCAP-LD-inspired)**: Immutable SHA-256-identified delegation certificates (`ID`, `Parent ID`, `Signer`, `Controllers`, and `Predicate` attenuation expressions such as `(when-op (edit delete) (allow-self))`) that allow any offline peer to verify mutation authority without contacting a central server.

_Candid gaps noted by Spritely_: No decentralized naming/identity yet (deferred to project **Brux** / petnames), no ergonomic UI for inspecting/revoking ZCAPs, no history-rewriting/tombstone compaction for abusive append-only entries, and no Signal-style forward secrecy preventing newly added room members from reading historical CRDT logs.

---

## 4. Failure Modes, Security & Pre-1.0 Caveats

- **Breaking Onion netlayer upgrade (`v0.19.0`)**: Rewriting the Onion netlayer from v0 to v1 (generating keypairs via GnuTLS instead of delegating to the Tor daemon) automatically regenerates `.onion` addresses when restoring persisted v0 data—**permanently invalidating all distributed sturdyrefs** pointing to old `.onion` hosts.
- **3- and 4-party handoff failures (`#1015`)**: `v0.19.0` explicitly ships `goblins relay` as alpha quality with known multi-party CapTP third-party handoff failures (`#1015`) and transport support limited to WebSocket and Tor (no QUIC/Iroh/WebRTC hole punching yet).
- **Broken cross-language interop & spec churn**: Both `v0.18.0` and `v0.19.0` bumped/changed OCapN wire semantics (`op:start-session` `crypto-version`, key/signature representations), leaving Racket Goblins temporarily unable to interoperate with Guile Goblins. Meanwhile, `ocapn/ocapn` still tracks unresolved denial-of-service / resource-exhaustion issues (`#241` sender-imposed storage obligations, `#231`–`#233` netlayer overload mitigations).
- **WebSocket signing oracle (fixed in `v0.18.0`)**: Prior to `v0.18.0`, the WebSocket netlayer's designator authentication had a signing-oracle flaw—underscoring the need for strict domain separation in custom netlayer handshakes.

---

## 5. Comparison vs. OCap RPC & Decentralized Capability Stacks (2026)

| Dimension                      | **Spritely Goblins `v0.19` / OCapN**                       | **Cap'n Proto `1.4` / `capnp-rust`**           | **Cloudflare Cap'n Web (2025–2026)**        | **UCAN `1.0` / ZCAP `v0.4` / Meadowcap**                        |
| :----------------------------- | :--------------------------------------------------------- | :--------------------------------------------- | :------------------------------------------ | :-------------------------------------------------------------- |
| **Primary Focus**              | P2P distributed actors + CapTP + stateless Noise XK relays | High-throughput zero-copy binary OCap RPC      | Browser/Workers JS/TS OCap RPC over HTTP/WS | Offline-verifiable delegated capability tokens                  |
| **Wire / Encoding**            | **Syrup** (canonical) + CapTP + Noise XK                   | Zero-copy Cap'n Proto segments + Level 1–3 RPC | JSON-based promise-pipelined RPC            | DAG-CBOR (`UCAN 1.0`) / JSON-LD (`ZCAP`) / binary (`Meadowcap`) |
| **Promise Pipelining**         | Native (`<-` + `op:deliver-only` `<-np`)                   | Native (multi-hop pipeline)                    | Native (single-RTT chained calls)           | N/A (stateless invocation tokens)                               |
| **Offline / Partitioned Auth** | Requires layered ZCAP + CRDT (Brassica prototype)          | No (session-bound capabilities)                | No (session-bound stubs)                    | **Yes** (self-contained cryptographic delegation chains)        |
| **NAT Traversal / Relays**     | Stateless federated Noise XK relays (WS/Tor; alpha)        | External transport (TCP/TLS/QUIC)              | HTTP/WebSocket to Cloudflare edge           | Transport-agnostic (Iroh, Willow, HTTP)                         |
| **Browser / Wasm Story**       | **Hoot `0.10.0`** (Guile Scheme → Wasm)                    | `capnp-rust` Wasm / FFI                        | Native JS/TS (zero Wasm overhead)           | Rust/TS/Wasm SDKs                                               |
| **Maturity (`2026-12`)**       | Pre-1.0 / Alpha relays; Guile-centric                      | Production mature                              | Production on Cloudflare Workers            | `UCAN 1.0` / `ZCAP v0.4` / `Meadowcap` active specs             |

Cross-references in this catalog:

- [Cap'n Proto 1.4 & `capnp-rust` 0.25.6 Zero-Copy OCap RPC](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md)
- [Cloudflare Cap'n Web Promise-Pipelined OCap RPC](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)
- [UCAN 1.0 Delegation & Invocation](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
- [W3C CCG ZCAP v0.4.0 & Agentic Delegation](./w3c-ccg-zcap-v040-2025-2026-authorization-capabilities-vcalm-10-http-signatures-agentic-delegation-and-vs-ucan-10-meadowcap-and-biscuit-for-id-and-fleet-2026.md)
- [Meadowcap Capabilities vs. Keyhive & UCAN for `id`](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive & Iroh 1.0](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [Arti 1.4 to 2.9 Rust Tor & Onion Services](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md)
- [ActivityPub FEPs & Fedify 2.4 vs. ATProto & Willow](./activitypub-fep-8b32-fep-ef61-fep-fe34-and-fedify-24-2025-2026-eddsa-mldsa44-object-integrity-proofs-portable-did-key-objects-vs-atproto-and-willow-for-id-2026.md)

---

## 6. Concrete Relevance & Actionable Ideas for `developing-today/code`

1. **Adopt the online-vs-offline capability split in `id` (not the Guile runtime)**:
   - Keep **Iroh + Willow/Meadowcap + Keyhive** (or **UCAN 1.0**) for `id`'s Rust/Wasm/Android local-first stack, and **Cap'n Web** for Cloudflare Workers RPC.
   - Apply Brassica Chat's explicit 4-layer boundary when designing `id` collaborative rooms: use session-bound capabilities (`Cap'n Web` / Iroh RPC) for live coordination, and replicate signed offline attenuation certificates (`UCAN 1.0` / `Meadowcap` / `Keyhive` ops) inside the CRDT/sync log so disconnected peers can verify edits without a central server.
2. **Stateless Noise XK fallback relay pattern for `fleet` / Cloudflare**:
   - Spritely's `Controller`/`Endpoint` stateless relay architecture reinforces the same design invariant as Iroh relays: relays should route opaque E2EE frames with zero durable user-data storage, keeping self-hosted `fleet` relay nodes trivially replaceable and legally/operationally minimal.
3. **Track OCapN "First Consensus Draft" (`ocapn/ocapn#272`) before considering interop**:
   - Do not build a Rust or Roc OCapN/Syrup implementation until `ocapn/ocapn` freezes its first consensus draft (`#272`/`#307`), resolves concrete encoding (`#275`), and closes sender-storage DoS mitigations (`#241`). Re-evaluate in mid-2027.

---

## 7. Verification & Primary Sources

- **Spritely Goblins `v0.19.0` Release Announcement (`2026-12-22`)**: [https://spritely.institute/news/spritely-goblins-v0-19-0-end-to-end-encrypted-relays.html](https://spritely.institute/news/spritely-goblins-v0-19-0-end-to-end-encrypted-relays.html)
- **End-to-End Encrypted Relays for OCapN (`2026-10-15`)**: [https://spritely.institute/news/end-to-end-encrypted-relays-for-ocapn.html](https://spritely.institute/news/end-to-end-encrypted-relays-for-ocapn.html)
- **Spritely Goblins `v0.18.0`: Sleepy Actors (`2026-04-21`)**: [https://spritely.institute/news/spritely-goblins-v0-18-0-sleepy-actors.html](https://spritely.institute/news/spritely-goblins-v0-18-0-sleepy-actors.html)
- **Hoot `0.10.0` Release Announcement (`2026-10-28`)**: [https://spritely.institute/news/hoot-0-10-0-released.html](https://spritely.institute/news/hoot-0-10-0-released.html)
- **Composing Capability Security and CRDTs / Brassica Chat (`2025-11-24`)**: [https://spritely.institute/news/composing-capability-security-and-conflict-free-replicated-data-types.html](https://spritely.institute/news/composing-capability-security-and-conflict-free-replicated-data-types.html)
- **OCapN Specification Issue Tracker (`ocapn/ocapn`)**: [https://github.com/ocapn/ocapn/issues](https://github.com/ocapn/ocapn/issues)
- **Spritely Institute News & Architecture Portal**: [https://spritely.institute/](https://spritely.institute/)
- **Independent Technical Breakdown of Goblins `v0.19.0` (`2026-12-22`)**: [https://innovative-production.jp/en/news/spritely-goblins-v0-19-0-noise-xk-e2ee-ocapn-relays-2026](https://innovative-production.jp/en/news/spritely-goblins-v0-19-0-noise-xk-e2ee-ocapn-relays-2026)
