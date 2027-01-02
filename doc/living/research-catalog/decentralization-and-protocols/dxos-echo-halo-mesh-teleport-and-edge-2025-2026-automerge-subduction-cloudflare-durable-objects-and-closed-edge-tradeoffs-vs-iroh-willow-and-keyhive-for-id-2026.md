# DXOS (`ECHO`, `HALO`, `MESH` Teleport & `EDGE`, 2025–2026): Automerge `Subduction`, Cloudflare Durable Objects Replication, and Closed-EDGE Trade-Offs vs. Iroh, Willow & Keyhive for `id`

- **Category:** Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Lane / Series:** Research Library Lane 2 — `research-library-lane2-b250-v1`
- **Researched:** 2027-01-02 (covers DXOS documentation updated Nov 19, 2026 and `dxos/dxos` `automerge-repo` 3 / `Subduction` migration)
- **Tracking:** `Refs #20785`

## Executive Summary

**DXOS** ([`dxos/dxos`](https://github.com/dxos/dxos/pulls), MIT-licensed TypeScript client SDKs with Rust-backed `@dxos/automerge` CRDTs per [OpenHaven, Jul 2026](https://openhaven.net/protocols/dxos/)) is a full-stack local-first P2P application platform composed of four layers: **HALO** (cryptographic identity, device graphs, and credentialed space membership), **ECHO** (reactive peer-to-peer graph database built on Automerge documents and append-only feeds), **MESH** (direct peer-to-peer swarms and the **Teleport** multiplexed session protocol), and **EDGE** (a Cloudflare Workers + Durable Objects always-online replication, signaling, and compute layer).

DXOS's late-2026 architecture ([`EDGE Architecture`](https://dxos.org/docs/edge/concepts/architecture/), [`MESH Teleport`](https://dxos.org/docs/mesh/concepts/teleport/), and [`EDGE Replication`](https://dxos.org/docs/edge/concepts/replication/), all updated Nov 19, 2026) is an unusually clear real-world blueprint for hybrid P2P + Cloudflare Durable Object sync: every space runs dual replicators (**`SubductionAutomergeReplicator`** for Automerge documents via `Subduction` compact-history summaries and **`FeedReplicator`** for space credential/control feeds) while still allowing direct device-to-device sync over MESH Teleport. Its primary strategic limitation for `developing-today/code` (`id`, `fleet`, `super`) is that **EDGE is closed-source and DXOS-operated only**—there is no self-hosted EDGE server, and EDGE currently requires a DXOS account.

## Layered Architecture: HALO, ECHO, MESH Teleport & EDGE

### 1. MESH & Teleport Multiplexed Sessions

As specified in the [DXOS Teleport documentation](https://dxos.org/docs/mesh/concepts/teleport/), a **swarm** is the set of direct links a device maintains for one space, identity, or invitation. Over each direct link, both peers open a single **Teleport** session that multiplexes named byte channels (analogous to HTTP/2 streams) and attaches named protocol **extensions**. An extension activates only when both peers register the exact same version (unsupported extensions are skipped rather than downgraded):

| Teleport Extension                | Layer      | Role & Auth Ordering                                                                                                                                 |
| :-------------------------------- | :--------- | :--------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dxos.mesh.teleport.auth`         | ECHO, HALO | Proves each peer holds a key admitted to the space or identity (via `RpcExtension` on channel `rpc`).                                                |
| `dxos.mesh.teleport.replicator`   | ECHO, HALO | Replicates append-only space feeds. **Opens alongside `auth` and does not wait for it**—feeds can begin replicating before authentication completes. |
| `dxos.mesh.teleport.automerge`    | ECHO       | Replicates space Automerge documents. Added **only after** peer authentication succeeds.                                                             |
| `dxos.mesh.teleport.gossip`       | ECHO, HALO | Carries presence announcements (added post-auth).                                                                                                    |
| `dxos.mesh.teleport.notarization` | ECHO       | Requests another member to write a credential to the space (post-auth, `RpcExtension`).                                                              |
| `dxos.halo.invitations`           | HALO       | Runs host-to-guest invitation flow on invitation links (no `auth` extension; relies on invitation auth method, or `none`).                           |

When a direct link drops, the session and extensions close; the swarm opens a fresh link and replication resumes from each peer's already-stored state.

### 2. ECHO Dual-Data Model & `Subduction` (`automerge-repo` 3)

An ECHO **Space** stores two distinct data streams replicated identically over both MESH Teleport and EDGE ([`Replication and backup`](https://dxos.org/docs/edge/concepts/replication/)):

- **Feeds (`FeedReplicator`):** Append-only block feeds carrying space membership, credentials, and control metadata (`SpaceStateMachine`).
- **Automerge Documents (`SubductionAutomergeReplicator`):** Application graph objects stored in Automerge documents (with late-2026 PRs migrating `dxos/dxos` to **`automerge-repo` 3 and `Subduction` everywhere** per [`dxos/dxos` PRs](https://github.com/dxos/dxos/pulls) and adding `storage: 'space' | 'identity' | 'device'` scopes in [PR #13475](https://app.semanticdiff.com/gh/dxos/dxos/pull/13475/overview)). `Subduction` synchronizes Automerge documents by comparing compact summaries of their history.

### 3. EDGE: Cloudflare Workers + Durable Objects Always-Online Peer

As detailed in [`EDGE Architecture`](https://dxos.org/docs/edge/concepts/architecture/), EDGE is implemented as a suite of **Cloudflare Workers** backed by single-writer **Durable Objects** keyed per space, identity, or agent:

- **Entry points:** WebSockets terminate at the **Router** (routes messages between an identity's devices and runs MESH signaling); HTTP requests enter the edge Worker, authenticate via the caller's **HALO identity**, and dispatch to path-owned services (`/db`, `/identity`, `/compute`, `/kms`, `/hub`, `/ai`, `/blob`, `/registry`).
- **Copy, not authority:** Because a space's Durable Objects run in one place at a time, EDGE needs no cross-server write coordination, yet it merges CRDT changes identically to client devices—never acting as a conflict-resolution authority. Changes may arrive via both EDGE and a direct MESH link and are applied idempotently once.
- **Opt-out & access tiers:** `Space.setEdgeReplication(false)` disables EDGE replication per space (falling back to online-only direct MESH sync, losing cloud backup/indexing/compute). At the lowest `pull`-only access level, EDGE relays a space without reading it; indexing and `/compute` require higher grants. `Space.exportSpace` and `Space.importSpace` provide archive portability with or without EDGE.

## Design Trade-Offs & Failure Modes

1. **Closed-source EDGE & account lock-in:** Although client packages (`@dxos/automerge`, `@dxos/echo-*`, `@dxos/react-ui-editor`) are MIT-licensed, [DXOS's own documentation](https://dxos.org/docs/edge/concepts/architecture/) states explicitly: _"DXOS operates every environment. There is no self-hosted EDGE, and its source is not public,"_ and EDGE only serves identities linked to a DXOS account. Without self-hostable EDGE, teams wanting always-online replication must either depend on DXOS's hosted Cloudflare infrastructure or disable EDGE and lose async offline convergence.
2. **Pre-auth feed replication surface:** Because `dxos.mesh.teleport.replicator` opens alongside `dxos.mesh.teleport.auth` without waiting for auth, feeds can start replicating before a peer proves space membership; on an already-open space, an auth failure logs and leaves the session open ([`Teleport`](https://dxos.org/docs/mesh/concepts/teleport/)).
3. **No extension version negotiation:** Teleport skips mismatched extension versions rather than downgrading, requiring tightly synchronized protocol upgrades across peers.
4. **TypeScript-first stack:** Unlike Rust-native Iroh/Willow/Keyhive stacks, DXOS's ECHO/HALO/MESH control planes are TypeScript-first (delegating only Automerge/CBOR hot paths to Rust/Wasm/native bindings), creating friction for native Rust/Roc/Android backends.

## Comparison Against Lane 2 Local-First & P2P Stacks

| Stack                                  | CRDT / Data Model                                      | Identity & AuthZ                                        | Transport / Always-Online Relay                         | Self-Hostable Relay                              | License                          |
| :------------------------------------- | :----------------------------------------------------- | :------------------------------------------------------ | :------------------------------------------------------ | :----------------------------------------------- | :------------------------------- |
| **DXOS (`ECHO`/`HALO`/`MESH`/`EDGE`)** | Automerge (`Subduction`) + append-only Feeds           | HALO device/space credentials (`SpaceStateMachine`)     | MESH Teleport (direct P2P) + Cloudflare Workers/DO EDGE | **No** (EDGE is closed-source, DXOS-hosted only) | MIT (client SDKs); closed (EDGE) |
| **Iroh + Willow + Meadowcap**          | 3D namespace/subspace/path entries + BLAKE3/BAB slices | Meadowcap capability tokens (communal/owned namespaces) | Iroh QUIC/NAT traversal + self-hostable relays          | **Yes**                                          | Apache-2.0 / MIT                 |
| **Automerge + Keyhive**                | Automerge CRDT docs                                    | Keyhive CGKA / BeeKEM capability-based E2EE             | Agnostic (`automerge-repo` / `Subduction` / Iroh)       | **Yes**                                          | MIT / Apache-2.0                 |
| **WNFS `0.3.0`**                       | Private Forest HAMT + IPLD                             | RSA `NameAccumulator` + skip-ratchet capabilities       | CAR mirror / IPFS / HTTP                                | **Yes**                                          | Apache-2.0 / MIT                 |

## Concrete Relevance to `developing-today/code` (`id`, `fleet`, `super`, Cloudflare)

- **Cloudflare Durable Objects pattern to borrow (without adopting closed EDGE):** DXOS validates the exact **one-Durable-Object-per-Space + non-authoritative CRDT peer** pattern on Cloudflare Workers—giving single-writer storage locality without centralized conflict arbitration. For `id` and `fleet`, we can implement the same pattern in open source using **Cloudflare Durable Objects + Iroh/Willow/Automerge (`Subduction`)** while keeping full self-hosting parity on Talos/Nix.
- **Keep `id` on open, Rust-native foundations:** Because DXOS EDGE is closed-source and ECHO/HALO are TypeScript-first, `id` should not adopt DXOS as a dependency; instead, track DXOS's **`Subduction`** Automerge sync protocol and its **per-space `setEdgeReplication` + `pull`-only blind-relay** tiering as design references alongside Iroh, Willow, and Keyhive.

## Related Research Catalog Entries

- [Willow Protocol & Meadowcap Final (2026): 3D RBSR, LCMUX, Drop Format & `willow25`](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
- [Willow Transfer Protocol (WTP, Oct 2026): BAB Verifiable Slices, Relative Meadowcap & `iroh-willow`](./willow-transfer-protocol-wtp-oct-2026-bab-verifiable-slices-relative-meadowcap-and-iroh-willow-2026.md)
- [WNFS `0.3.0` (WebNative File System): Private Forest HAMT, RSA `NameAccumulator`, Skip-Ratchet & CAR Mirror vs. Iroh, Willow & Keyhive](./wnfs-030-webnative-file-system-private-forest-hamt-rsa-nameaccumulator-skip-ratchet-and-car-mirror-vs-iroh-willow-and-keyhive-for-id-2026.md)
- [WebXDC Realtime Iroh Channels & Broadcast Privacy Semantics](./webxdc-realtime-iroh-channels-and-broadcast-privacy-semantics-2026.md)
- [`yrs` `0.25`–`0.28` (2025–2026): Rust Yjs CRDT, `ywasm`, C-FFI, Deep-Nesting DoS & Reporter Node Rewrite](./yrs-025-to-028-2025-2026-rust-yjs-crdt-ywasm-c-ffi-deep-nesting-dos-and-reporter-node-rewrite-2026.md)
- [ZeroMQ `4.3.5` (ZMTP `3.1`, CurveZMQ) & NNG `1.12`–`2.0-rc2` (2025–2026): Brokerless Scalability Protocols vs. NATS, Zenoh & Iroh](./zeromq-435-zmtp-31-curvezmq-and-nng-112-to-20-rc2-2025-2026-brokerless-scalability-protocols-dtls-13-anng-rust-and-vs-nats-zenoh-iroh-for-fleet-super-and-id-2026.md)
