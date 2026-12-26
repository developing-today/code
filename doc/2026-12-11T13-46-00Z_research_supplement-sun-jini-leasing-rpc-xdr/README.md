# Supplement — Sun Microsystems Distributed Lineage: ONC RPC/XDR, Jini Leasing & Network Fallacies

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track A record, §4.2, §4.5 & §4.6 (`IDEA-TA-01`, `id-lease`) — [`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
- **Cells covered:** `A25`–`A27` (batch `21513-b19`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §5 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track A §4.2, §4.5, and §4.6 examine Sun Microsystems' distributed-systems architecture — **ONC RPC / XDR**, **Jini (Apache River)**, and **Peter Deutsch's Eight Fallacies of Distributed Computing** — culminating in Track A's proposal for a unified ID lease contract (`id-lease`, `IDEA-TA-01`). While `21513-b10` covered NFS, NeWS, and Java's `SecurityManager`, this supplement anchors the RPC/XDR wire-neutrality lineage and distributed leasing mechanics in five primary specifications.

## 2. Explicit wire representation & RPC boundaries — XDR & ONC RPC (`A25`)

- **XDR — External Data Representation (RFC 4506, source S1):** Standardizes a machine-independent binary encoding (big-endian fixed-width integers, IEEE 754 floats, 4-byte aligned opaque/string lengths, discriminated unions) so heterogeneous architectures exchange typed records without relying on host struct layouts.
- **ONC RPC v2 (RFC 5531, source S2):** Pairs XDR with explicit `(program, version, procedure)` dispatch tuples, transaction IDs (`xid`), and pluggable authentication flavors, making version negotiation and partial failure explicit on the wire rather than hiding them behind transparent local-object proxies.
- **Eight Fallacies of Distributed Computing (source S5):** Formulated at Sun (Peter Deutsch, James Gosling, et al.) to warn against treating remote calls like local memory references (_the network is reliable, latency is zero, bandwidth is infinite, topology doesn't change, transport cost is zero_).
- **Inference for ID:** ID's explicit versioned Postcard wire envelopes (`#5808`) and pre-flight capability negotiation honor XDR/ONC RPC's core discipline: never disguise a lossy remote call as an infallible local function call.

## 3. Distributed leasing — Jini / Apache River & modern etcd Lease APIs (`A26`)

- **Apache River / Jini Architecture (source S3):** Replaced fragile indefinite remote locks and manual cleanup callbacks with **time-bounded leases**. Every distributed resource grant (service registration, event subscription, transaction participant, lookup entry) carries an explicit duration; if the holder crashes or partitions and fails to renew before expiration, the grantor reclaims the resource automatically with zero orphaned state.
- **Modern Lease APIs (`etcd`, source S4):** Operationalize Jini's model via explicit `LeaseGrant(TTL)` -> `LeaseID`, streaming `LeaseKeepAlive` heartbeats, and `LeaseRevoke`, attaching multiple keys or ephemeral subscriptions to a single lease so a single disconnect cleans up an entire client session atomically.

## 4. Unified `id-lease` contract across Shape A P2P & Shape B hubs (`A27`)

| ID Resource Domain           | Without Leases (Failure Mode)                               | With Unified `id-lease` (`IDEA-TA-01`)                           | Shape A P2P vs. Shape B Hub Behavior                      |
| :--------------------------- | :---------------------------------------------------------- | :--------------------------------------------------------------- | :-------------------------------------------------------- |
| **Live query subscriptions** | Dead sockets leak fan-out buffers forever                   | Session lease expires after missed keepalive; view state evicted | Hub reclaims RAM in seconds; P2P peer pauses delta stream |
| **Delegated capabilities**   | Revocation requires global synchronous online check         | Short-lived lease bounds exposure across offline partitions      | Offline peers honor expiry locally; hubs renew seamlessly |
| **Presence & locks**         | Crashed user stays "online" or holds edit lock indefinitely | Ephemeral presence/lock tied to session `LeaseID`                | Automatic clean release on crash or NAT drop              |

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** IETF RFC 4506 — _XDR: External Data Representation Standard_: <https://datatracker.ietf.org/doc/html/rfc4506>
- **S2:** IETF RFC 5531 — _RPC: Remote Procedure Call Protocol Specification Version 2_: <https://datatracker.ietf.org/doc/html/rfc5531>
- **S3:** Apache River (Jini Network Technology) — _Project & Architecture_: <https://river.apache.org/>
- **S4:** etcd Documentation — _gRPC API & Lease Primitives_: <https://etcd.io/docs/latest/learning/api/>
- **S5:** _Fallacies of Distributed Computing_ (Sun Microsystems / Peter Deutsch lineage): <https://en.wikipedia.org/wiki/Fallacies_of_distributed_computing>
- **Eight Fallacies of Distributed Computing (source S5):** Formulated at Sun (Peter Deutsch, James Gosling, et al.) to warn against treating remote calls like local memory references (_the network is reliable, latency is zero, bandwidth is infinite, topology doesn't change, transport cost is zero_).
  | ID Resource Domain | Without Leases (Failure Mode) | With Unified `id-lease` (`IDEA-TA-01`) | Shape A P2P vs. Shape B Hub Behavior |
  | :--- | :--- | :--- | :--- |
  | **Live query subscriptions** | Dead sockets leak fan-out buffers forever | Session lease expires after missed keepalive; view state evicted | Hub reclaims RAM in seconds; P2P peer pauses delta stream |
  | **Delegated capabilities** | Revocation requires global synchronous online check | Short-lived lease bounds exposure across offline partitions | Offline peers honor expiry locally; hubs renew seamlessly |
  | **Presence & locks** | Crashed user stays "online" or holds edit lock indefinitely | Ephemeral presence/lock tied to session `LeaseID` | Automatic clean release on crash or NAT drop |
- **S1:** IETF RFC 4506 — _XDR: External Data Representation Standard_: <https://datatracker.ietf.org/doc/html/rfc4506>
- **S2:** IETF RFC 5531 — _RPC: Remote Procedure Call Protocol Specification Version 2_: <https://datatracker.ietf.org/doc/html/rfc5531>
- **S3:** Apache River (Jini Network Technology) — _Project & Architecture_: <https://river.apache.org/>
- **S4:** etcd Documentation — _gRPC API & Lease Primitives_: <https://etcd.io/docs/latest/learning/api/>
- **S5:** _Fallacies of Distributed Computing_ (Sun Microsystems / Peter Deutsch lineage): <https://en.wikipedia.org/wiki/Fallacies_of_distributed_computing>
