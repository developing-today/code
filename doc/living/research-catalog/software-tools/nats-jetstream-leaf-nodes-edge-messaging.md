# NATS JetStream, Superclusters & Leaf Nodes for Edge-to-Core Messaging

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 2 — Decentralization & Protocols (`research-library-lane2-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

**NATS** scales from a single binary to a global multi-region fabric using four distinct connection topologies—**clients** (port `4222`), intra-cluster **routes** (port `6222`), inter-cluster **gateways** (port `7222`), and edge **leaf nodes** (port `7422`)—layered with **JetStream** for Raft-replicated persistent streams and **Operator Mode** for decentralized Ed25519 NKey/JWT multi-tenancy ([NATS Topologies Deep Dive](https://docs.nats.io/learn/topologies/)).

## Verified Topology Architecture & Production Pitfalls

### 1. Super-Clusters & Geo-Affinity

- **Cluster vs. Super-Cluster**: Servers inside one region form a full-mesh cluster over **routes** (`6222`). Stretching a single cluster across WAN regions causes route traffic to flood the slow link; instead, join independent regional clusters with **gateways** (`7222`) into a **super-cluster** ([NATS Super-Clusters](https://docs.nats.io/learn/topologies/super-clusters)).
- **Gateway Gossip & Geo-Affinity**: Gateways gossip cluster topology automatically. Queue-group subscribers leverage **geo-affinity**—NATS delivers published work to a local regional worker first, keeping steady-state traffic off cross-region links.
- **Two Operational Traps**:
  1. _Silent Misconfigured Gateway Names_: A typo in a remote cluster name logs continuous `Failing connection to gateway ...` retries even though the reverse connection and gossip still make cross-region traffic appear to work.
  2. _Centralized Workers Defeating Geo-Affinity_: Placing queue subscribers in only one region forces every remote publish across the gateway on steady state; run queue subscribers in every producing region ([NATS Super-Clusters](https://docs.nats.io/learn/topologies/super-clusters)).

### 2. Leaf Nodes for Edge, Homelab & Firewalled Sites

- **Outbound-Only Hub Connection**: A **leaf node** dials _outbound_ to a hub cluster on port `7422` (no inbound firewall ports required at the edge/factory/laptop) and bridges matching subject interest bidirectionally over that single link ([NATS Leaf Nodes](https://docs.nats.io/learn/topologies/leaf-nodes)).
- **Address-Space Hiding**: Local edge clients connect to the leaf server normally and remain invisible to the hub—hundreds or thousands of edge clients collapse into one leaf connection on the hub.
- **JetStream Domain Isolation Pitfall**: A leaf node's local JetStream store collides with the hub's JetStream unless the leaf is assigned its own **JetStream domain**. Once isolated by domain, use JetStream **Mirrors and Sources** to replicate streams asynchronously across intermittent edge links ([NATS Leaf Nodes](https://docs.nats.io/learn/topologies/leaf-nodes)).

### 3. Browser / WebSocket Integration

- **HttpOnly `jwt_cookie` Auth**: In Operator Mode, `nats-server` supports authenticating browser WebSocket clients via an `HttpOnly` `jwt_cookie` (avoiding private NKey seeds in browser JS), with user connections restricted to `WEBSOCKET` and constrained by explicit origin checks ([NATS Browsers and Origins](https://docs.nats.io/learn/websocket/browsers-and-origins)).

## Relevance to `Fleet`, `Launchpad` & Homelab Edge Topologies

- **Firewalled Homelab / Mobile Edge**: Running a local NATS leaf node with a dedicated JetStream domain provides local-first buffering during WAN outages and seamless outbound reconnection to cloud hubs without punching NAT holes ([Multi-Transport Carriers](../topics-concepts/multi-transport-carriers.md)).
- **Zero-Server-User-List Multi-Tenancy**: Pairing leaf nodes with Operator Mode NKeys/JWTs ([NATS NKeys & Decentralized JWT Auth (Starter Draft)](../protocols-standards/nats-nkeys-decentralized-jwt-auth.md)) lets tenants mint and revoke scoped credentials without touching core server configs.

## Related Catalog Entries

- [NATS NKeys & Decentralized JWT Auth (Starter Draft)](../protocols-standards/nats-nkeys-decentralized-jwt-auth.md)
- [Multi-Transport Carriers](../topics-concepts/multi-transport-carriers.md)
- [WebTransport & WebRTC](../protocols-standards/webtransport-webrtc.md)
- [Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Sources

- [NATS Documentation — Topologies Deep Dive](https://docs.nats.io/learn/topologies/)
- [NATS Documentation — Super-Clusters](https://docs.nats.io/learn/topologies/super-clusters)
- [NATS Documentation — Leaf Nodes](https://docs.nats.io/learn/topologies/leaf-nodes)
- [NATS Documentation — WebSocket Browsers and Origins](https://docs.nats.io/learn/websocket/browsers-and-origins)
