---
title: "Workers VPC + Hyperdrive vs. D1 Sessions Routing for Launchpad & Fleet"
lane: "databases-authz-infra"
batch: "lane4-b065"
status: "r2"
date: "2026-12-28"
next_refresh_at: "2027-03-28"
refs:
  - "#20785"
tags:
  - "cloudflare"
  - "workers-vpc"
  - "hyperdrive"
  - "d1"
  - "launchpad"
  - "fleet"
related_items:
  - ./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md
  - ../crosscutting/declarative-cf-turso-deploy.md
  - ../software-tools/turso-libsql.md
---

# Workers VPC + Hyperdrive vs. D1 Sessions Routing for `launchpad` & `fleet`

## 1. Executive Summary & Positioning

Edge Cloudflare Workers powering `launchpad` and `fleet` face two distinct persistence requirements: (1) **private-network transactional access** to backend PostgreSQL clusters running in GCP or the homelab without exposing public TCP ports, and (2) **globally low-latency metadata reads** for catalog lookups, feature flags, and session state without sacrificing read-your-own-writes consistency.

Cloudflare's 2026 platform provides two complementary primitives that should be routed by workload shape rather than treated as mutually exclusive:

- **Workers VPC + Hyperdrive (Beta, Recommended for Private Postgres)**: Routes Worker SQL traffic through Hyperdrive's global connection pool and query cache -> a reusable TCP VPC Service -> an outbound `cloudflared` tunnel into the private network, eliminating legacy Cloudflare Access applications and service tokens ([Connect Hyperdrive via Workers VPC](https://developers.cloudflare.com/hyperdrive/configuration/connect-to-private-database-vpc/)).
- **Cloudflare D1 Global Read Replication + Sessions API**: Automatically spins up regional SQLite read replicas at no extra cost and enforces **sequential consistency** (read-your-own-writes + writes-follow-reads) via opaque session bookmarks propagated in HTTP headers (`x-d1-bookmark`) ([D1 Global Read Replication](https://developers.cloudflare.com/d1/best-practices/read-replication/)).

## 2. Architecture, Protocols & State Models

### 2.1 Workers VPC + Hyperdrive Private-Database Path

The full request path from edge Worker to private PostgreSQL is:

`Cloudflare Worker (env.HYPERDRIVE)` -> `Hyperdrive (Edge Connection Pool + Query Cache)` -> `TCP VPC Service (TLS / Private CA / mTLS)` -> `Cloudflare Tunnel (cloudflared outbound)` -> `Private Postgres (e.g., 10.0.0.5:5432)`.

Key operational mechanics ([Cloudflare Workers VPC Private Database Example](https://developers.cloudflare.com/workers-vpc/examples/private-database/); [Workers VPC Overview](https://developers.cloudflare.com/workers-vpc/)):

1. **Zero Public Ingress**: `cloudflared` dials outbound from the private VPC or homelab LAN to Cloudflare; no firewall inbound ports, public DNS hostnames, or Access service tokens are required (unlike the older Tunnel + Access method).
2. **Declarative CLI Setup (`cf` / `wrangler`)**:
   - Create a reusable TCP VPC Service (`cf workers-vpc services create --name my-postgres-db --type tcp --tcp-port 5432 --app-protocol postgresql --host-ipv4 <PRIVATE_IP> --host-network-tunnel-id <TUNNEL_ID>`), optionally attaching private CAs or client mTLS certificates via `--tls-settings-certificate-authority` and `--tls-settings-client-certificate`.
   - Bind Hyperdrive to the VPC Service (`cf hyperdrive create --origin-service-id <VPC_SERVICE_ID> --origin-scheme postgresql ...`), exposing `env.HYPERDRIVE` to the Worker.
3. **Zero-Trust Egress Integration**: Workers VPC also supports Cloudflare Mesh, Cloudflare WAN (GRE/IPsec/CNI), and Gateway egress policies (`cf1:network`), letting Workers reach internal homelab/GCP APIs under unified Zero Trust logging.

### 2.2 D1 Global Read Replication & Sessions API Consistency

Without a consistency framework, sending a write to D1's primary and immediately issuing a read to a nearby replica can return stale data due to replication lag. D1's **Sessions API** solves this deterministically:

- **Session Entrypoints**:
  - `env.DB.withSession()` / `withSession("first-unconstrained")`: Routes the first query to the nearest replica or primary; all subsequent queries in that session stay sequentially consistent.
  - `env.DB.withSession("first-primary")`: Forces the initial query to hit the primary for guaranteed freshest global state.
  - `env.DB.withSession(bookmark)`: Resumes from a previous session's bookmark (passed via `x-d1-bookmark` request/response header). When a write completes on primary and returns bookmark `100`, any subsequent read presenting bookmark `100` to a read replica waits until that replica catches up to `>= 100` before serving the query.
- **Observability Metadata**: Every `D1Result.meta` exposes `served_by_region` and `served_by_primary`, allowing `launchpad` and `fleet` telemetry to audit replica hit rates and regional tail latency.

## 3. Comparative Routing Matrix: Workers VPC + Hyperdrive vs. D1 Sessions

| Dimension                      | Workers VPC + Hyperdrive (Private Postgres)                                              | D1 Global Read Replication + Sessions API                                                  |
| ------------------------------ | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| **Primary Data Store**         | Self-hosted or managed PostgreSQL / MySQL in GCP VPC or homelab                          | Cloudflare-managed serverless SQLite (D1)                                                  |
| **Consistency Model**          | Full PostgreSQL ACID (`READ COMMITTED` / `SERIALIZABLE`); optional Hyperdrive read cache | Sequential consistency per session via `x-d1-bookmark`; writes serialize on single primary |
| **Global Read Latency**        | Pooled TLS handshake at edge + cached reads; uncached reads pay WAN RTT to origin DB     | Sub-10 ms edge reads served from automatic regional read replicas (no extra replica cost)  |
| **Scale & Storage Limits**     | Unbounded (governed by origin Postgres cluster)                                          | Bounded SQLite per-database limits (ideal for metadata, catalogs, per-tenant shards)       |
| **Private Network Access**     | Native via `cloudflared` Tunnel / Mesh / WAN + private CA & mTLS                         | Not applicable (Cloudflare-hosted edge storage)                                            |
| **Maturity / Cost (Dec 2026)** | Workers VPC is in Beta (free on all Workers plans during beta)                           | D1 GA; Read Replication + Sessions API production-ready                                    |

## 4. Routing Policy for `launchpad` & `fleet`

1. **Route to D1 + Sessions API (`mode: "auto"`)**:
   - Read-heavy global metadata: `launchpad` catalog listings, public package/game indexes, feature flags, redirect tables, and user profile lookups.
   - Enforce an HTTP middleware wrapper that extracts `request.headers.get("x-d1-bookmark") ?? "first-unconstrained"`, runs queries inside `env.DB.withSession(bookmark)`, and writes `session.getBookmark()` back into `x-d1-bookmark` on every response (or stores it in an HttpOnly cookie for browser SSR flows).
   - Run `PRAGMA optimize` after schema migrations/index creation as recommended in D1 release notes ([D1 Release Notes](https://developers.cloudflare.com/d1/platform/release-notes/)).
2. **Route to Workers VPC + Hyperdrive**:
   - Heavy relational writes, complex multi-table transactions, `pgvector` / C-SPANN embeddings, billing/audit ledgers, and homelab Threadripper cluster management services that live on private Postgres/CockroachDB instances.
   - Run **at least two redundant `cloudflared` tunnel replicas** in the private network, enforce TLS + private CA verification on the TCP VPC Service, and disable Hyperdrive query caching for read-after-write transactional paths (or scope caching strictly to idempotent read queries).

## 5. Failure Modes, Bottlenecks & Operational Risks

1. **Missing or Stripped `x-d1-bookmark` Headers**: If a browser client, CDN cache, or API gateway strips `x-d1-bookmark`, subsequent reads silently revert to `first-unconstrained`, re-introducing stale read-after-write anomalies across regions. Always include `x-d1-bookmark` in `Access-Control-Expose-Headers` / `Access-Control-Allow-Headers` for cross-origin apps.
2. **Single `cloudflared` Tunnel SPOF**: Running only one `cloudflared` daemon in the homelab or GCP VPC causes total Worker-to-Postgres outage during host reboots or daemon upgrades. High-availability deployments require >= 2 independent tunnel connectors.
3. **Hyperdrive Cache Staleness vs. Private-DB Write Paths**: Hyperdrive caches identical read queries by default; if a Worker mutates a row and immediately queries it through a cached Hyperdrive binding, stale rows can surface unless the query is non-cacheable or caching is disabled on the mutation-sensitive binding.
4. **Workers VPC Beta API Churn**: Cloudflare explicitly marks Workers VPC as **Beta** (APIs and CLI flags may change before GA); pin Wrangler/`cf` versions in Nix flakes and wrap binding configuration declaratively.

## 6. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - Workers VPC connects Hyperdrive to private TLS-enabled Postgres/MySQL databases via a TCP VPC Service + `cloudflared` without requiring Cloudflare Access applications or service tokens; it supports private CA and client mTLS certificates and is free on all Workers plans while in Beta ([Hyperdrive Workers VPC Docs](https://developers.cloudflare.com/hyperdrive/configuration/connect-to-private-database-vpc/); [Workers VPC Overview](https://developers.cloudflare.com/workers-vpc/)).
  - D1 Read Replication creates regional read replicas automatically at no additional cost, exposes `served_by_region` / `served_by_primary` in `meta`, and guarantees sequential consistency (read-your-own-writes and writes-follow-reads) when using `withSession()` and `x-d1-bookmark` ([D1 Read Replication Docs](https://developers.cloudflare.com/d1/best-practices/read-replication/)).
- **Vendor Claims (Requires Local Telemetry Validation)**:
  - Automatic replica activation/deactivation based on query traffic and edge-pooled connection acceleration via Hyperdrive are Cloudflare-documented behaviors whose exact p95/p99 latency improvements for Osseo/US-Central -> GCP/homelab origins should be measured in `fleet` synthetic probes.
- **Speculation & Open Design Items**:
  - Using D1 Sessions as a globally replicated read-through index for `launchpad` catalogs while keeping authoritative mutations in private Postgres via Workers VPC + Hyperdrive is architecturally clean, but requires a lightweight CDC/outbox worker to keep D1 projections within acceptable staleness bounds.

## 7. Cross-Platform, Wasm & Android Implications

- **Mobile & Browser Clients**: Android (`KMP`/OkHttp) and web clients talking to `launchpad` / `fleet` Edge APIs only need a ~10-line HTTP interceptor to persist and replay the latest `x-d1-bookmark` header per user session—delivering consistent global edge reads without shipping any database driver to the client.
- **Rust Workers (`workers-rs` / Wasm)**: Both `HYPERDRIVE` and `D1` bindings are exposed to Rust-compiled Cloudflare Workers (`wasm32-unknown-unknown`), though verifying `withSession(bookmark)` ergonomic wrappers in `workers-rs` is needed before migrating TS Workers to pure Rust.

## 8. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Launchpad`**: Serve the 298-game ROC Arcade Catalog, discovery search metadata, and user bookmarks from D1 (`mode: "auto"` + `x-d1-bookmark` interceptor) for sub-15 ms global reads, while routing creator billing/analytics writes to private Postgres over Workers VPC + Hyperdrive.
- **`Fleet`**: Use Workers VPC (`cloudflared` + Cloudflare Mesh) to let edge `Fleet` control-plane Workers reach private homelab Threadripper nodes and GCP Postgres job-state stores without opening a single public firewall port.
- **`Super` & `id`**: Keep `Super` workspace relational control planes on Hyperdrive-pooled Postgres or Durable Object SQLite, using D1 Sessions for lightweight edge auth/tenant routing tables.
- **`Roc`**: Stateless `Roc` edge handlers (or Rust-hosted `Roc` services) receive consistent session-scoped D1 read handles without managing regional database topology manually.

## 9. Related Catalog Entries

- [Cloudflare Workers VPC, Hyperdrive Private Databases & D1 Sessions Global Read Replication (2026)](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md)
- [Declarative Cloudflare & Turso Deployment](../crosscutting/declarative-cf-turso-deploy.md)
- [Turso / libSQL](../software-tools/turso-libsql.md)

## 10. Primary Citations

- [Connect to a Private Database Using Workers VPC (Recommended) — Cloudflare Hyperdrive Docs (Dec 8, 2026)](https://developers.cloudflare.com/hyperdrive/configuration/connect-to-private-database-vpc/)
- [Connect to a Private Database — Cloudflare Workers VPC Examples (Dec 8, 2026)](https://developers.cloudflare.com/workers-vpc/examples/private-database/)
- [Cloudflare Workers VPC Overview (Dec 22, 2026)](https://developers.cloudflare.com/workers-vpc/)
- [Global Read Replication & Sessions API — Cloudflare D1 Docs (Dec 8, 2026)](https://developers.cloudflare.com/d1/best-practices/read-replication/)
- [Cloudflare D1 Release Notes (Apr 2026)](https://developers.cloudflare.com/d1/platform/release-notes/)
