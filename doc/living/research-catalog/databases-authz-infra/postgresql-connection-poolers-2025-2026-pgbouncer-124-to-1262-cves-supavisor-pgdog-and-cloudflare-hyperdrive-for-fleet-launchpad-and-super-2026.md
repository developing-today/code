# PostgreSQL Connection Poolers (2025–2026): PgBouncer `1.24–1.26.2` Security Wave, Supavisor, PgDog vs. PgCat, and Cloudflare Hyperdrive for `fleet`, `launchpad`, and `super`

- **Category:** Databases, AuthZ & Infra (PostgreSQL Operations, Edge Pooling & Multi-Tenant Security)
- **Status:** Living Research Entry — Last verified December 28, 2026
- **Primary Issue Reference:** `Refs #20785`
- **Relevant Targets in `developing-today/code`:** `fleet` CloudNativePG clusters, `launchpad` Cloudflare Workers + Hyperdrive, `super` high-concurrency Postgres services

## Executive Summary

PostgreSQL's process-per-connection model still requires an external connection pooler for serverless, multi-tenant, and high-concurrency workloads—even with PostgreSQL `18–19` async I/O improvements (see [`./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md`](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)). Through 2025–2026, the PostgreSQL pooler landscape shifted sharply on both security and architecture:

1. **PgBouncer `1.24.1` → `1.26.2` (Apr 2025 – Dec 2026)** added LDAP auth, PostgreSQL 17 client-side direct TLS, `transaction_timeout`, and `query_wait_notify`, **but also endured a major wave of authentication and memory-safety CVEs** (`CVE-2025-2291`, `CVE-2025-12819`, `CVE-2026-6664`–`6667`, `CVE-2026-19888`, `CVE-2026-145679`, and `CVE-2026-145684`), making **`1.26.2+`** the mandatory production floor ([PgBouncer Changelog](https://www.pgbouncer.org/changelog.html), [GitHub Releases](https://github.com/pgbouncer/pgbouncer/releases)).
2. **Rust Pooler Transition (`PgCat` → `PgDog`):** `PgCat` became unmaintained in 2025, while **`PgDog`** emerged as the leading multi-threaded Rust pooler and sharding/replica-routing proxy ([FAUN 2026 Comparison](https://faun.dev/toolbox/compare-postgresql-connection-poolers/)).
3. **Supabase `Supavisor`** remains purpose-built for cloud-scale multi-tenant clusters (millions of connections, zero-downtime compute scaling), but carries significantly higher single-tenant latency/CPU overhead and lacks protocol-level prepared statements in transaction mode ([`supabase/supavisor`](https://github.com/supabase/supavisor), [Gold Lapel Comparison](https://goldlapel.com/books/you-dont-need-redis/pgbouncer-alternative-comparison)).
4. **Cloudflare `Hyperdrive` (2025–2026)** matured for Workers-to-Postgres deployments with **auto-configured Cloudflare Tunnel + Access Service Tokens** for private databases, **configurable origin connection counts**, and **`5×` faster regional prepared-statement cache hits**—provided multi-tenant/RLS workloads explicitly disable query caching (`--caching-disabled`) ([Cloudflare Hyperdrive Release Notes](https://developers.cloudflare.com/hyperdrive/platform/release-notes/)).

## 1. Comparative Matrix (Late 2026)

| Pooler | Language / Threading | Protocol Prepared Statements (Txn Mode) | Read/Write Splitting & Sharding | Primary Sweet Spot | Key 2026 Caveat |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **PgBouncer `1.26.2+`** | C (single-threaded event loop) | **Yes** (`max_prepared_statements`, since `1.21`) | No (single target per pool; `SO_REUSEPORT` for multi-core) | Default for CloudNativePG / single-tenant Postgres (`fleet`) | **Must run `>= 1.26.2`** due to 2025–2026 SCRAM/HBA/UAF CVEs |
| **PgDog** | Rust (multi-threaded) | Yes | **Yes** (replica routing, failover, Vitess-style sharding) | High-concurrency multi-core pooling + read scaling (`super`) | Newer ecosystem than PgBouncer (see [`./multigres-01-orioledb-and-pgdog-2026-vitess-style-postgres-sharding-undo-mvcc-vs-cockroachdb-and-spanner-for-fleet-and-super-2026.md`](./multigres-01-orioledb-and-pgdog-2026-vitess-style-postgres-sharding-undo-mvcc-vs-cockroachdb-and-spanner-for-fleet-and-super-2026.md)) |
| **PgCat** | Rust (multi-threaded) | Yes | Yes | Legacy deployments only | **Unmaintained since 2025** ([FAUN](https://faun.dev/toolbox/compare-postgresql-connection-poolers/)) |
| **Supavisor** | Elixir / BEAM (clustered) | **No** (protocol-level prepared statements unsupported) | Multi-tenant routing + zero-downtime compute resize | Multi-tenant DBaaS platforms (Supabase) | High single-tenant overhead (Tembo benchmark: ~21.7k TPS @ 100 clients, 80–160% higher latency than PgBouncer) |
| **Cloudflare Hyperdrive** | Cloudflare edge service | Yes (regional caching, up to `5×` faster hits) | Edge query caching (opt-out via `--caching-disabled`) | **Cloudflare Workers** (`launchpad`) → private/cloud Postgres | Must disable caching on RLS/tenant-scoped queries; soft max connections per plan |

## 2. PgBouncer `1.24.1`–`1.26.2` Security Audit (Mandatory Floor: `1.26.2`)

Operators running CloudNativePG `Pooler` CRDs (see [`./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)) or standalone PgBouncer instances must verify image tags against the 2025–2026 CVE wave ([PgBouncer Changelog](https://www.pgbouncer.org/changelog.html), [GitHub Releases](https://github.com/pgbouncer/pgbouncer/releases)):

| CVE | Fixed In | Impact & Trigger |
| :--- | :--- | :--- |
| **`CVE-2025-2291`** | `1.24.1` | Default `auth_query` ignored `VALID UNTIL`, allowing expired PostgreSQL passwords to authenticate. |
| **`CVE-2025-12819`** | `1.25.1` | Unauthenticated arbitrary SQL execution via `StartupMessage` `search_path` when `track_extra_parameters` includes `search_path` (common with Citus/PG18), `auth_user` is set, and `auth_query` uses unqualified operators. |
| **`CVE-2026-6664` / `6665` / `6666` / `6667`** | `1.25.2` | Unauthenticated SCRAM packet integer overflow crash (`6664`), malicious backend SCRAM nonce `strlcat()` stack overflow (`6665`), missing-SQLSTATE null deref (`6666`), and `KILL_CLIENT` missing `admin_users` check (`6667`). |
| **`CVE-2026-19888`** | `1.26.0` | Unauthenticated remote crash via SCRAM `client-final-message` omitting a nonce (affects nonexistent users too via mock SCRAM). |
| **`CVE-2026-145679`** | `1.26.2` | HBA `ldap` rules for non-replication connections mis-evaluated for replication connections (`1.25.0–1.26.1`), allowing unauthenticated login as users absent from `auth_file`. |
| **`CVE-2026-145684`** | `1.26.2` | Use-after-free crash when a database is killed/removed via `KILL` or reload while clients wait on the freed pool. |

## 3. Cloudflare Hyperdrive & Edge-to-Private-DB Architecture

Cloudflare Workers spin up stateless isolates per request and cannot hold persistent TCP/TLS pools to PostgreSQL. **Cloudflare Hyperdrive** bridges this gap by maintaining warm connection pools near the origin database and integrating directly with **Cloudflare Tunnel** ([Hyperdrive Release Notes](https://developers.cloudflare.com/hyperdrive/platform/release-notes/), [`./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md`](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md)):

- **Private Database Tunnel Automation (Jan 2025):** Creating a Hyperdrive config over a Cloudflare Tunnel automatically provisions the required Cloudflare Access application, Service Token, and access policies—pairing cleanly with Talos `cloudflared` ingress ([`./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md`](./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md)).
- **Configurable Origin Pool Bounds (Jul 2025):** Operators can cap Hyperdrive origin connections (minimum `5`, soft max per Workers plan) to avoid overwhelming smaller CloudNativePG or Neon instances ([`./neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md`](./neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md)).
- **RLS & Caching Safety Rule:** Never leave Hyperdrive query caching enabled on multi-tenant or Row-Level Security (RLS) endpoints—create separate Hyperdrive bindings with `--caching-disabled` and a dedicated least-privilege database role that cannot bypass RLS ([Panaversity Field Guide](https://agentfactory.panaversity.org/building-ai-workers/business-data-and-retrieval/field-guide-business-data-and-retrieval/)).

## 4. Concrete Recommendations for `developing-today/code`

1. **`fleet` (CloudNativePG on Talos):** Pin CloudNativePG's PgBouncer pooler image to **`>= 1.26.2`**, run transaction pooling with `max_prepared_statements > 0`, enable `transaction_timeout` and `query_wait_notify`, and keep a separate direct (non-pooled) connection string strictly for schema migrations, `LISTEN`/`NOTIFY`, and session advisory locks.
2. **`launchpad` (Cloudflare Workers → Private Postgres):** Use **Cloudflare Hyperdrive** over Cloudflare Tunnel with `--caching-disabled` for authenticated/RLS queries and explicit origin connection caps so Workers traffic spikes cannot exhaust `fleet` Postgres `max_connections`.
3. **`super` (High-Concurrency / Read-Replica Scaling):** Avoid adopting unmaintained `PgCat` or single-tenant `Supavisor`; evaluate **`PgDog`** when workloads outgrow single-threaded PgBouncer or require transparent read/write splitting and sharding.

## Primary References

- [PgBouncer Official Changelog (`1.21.0`–`1.26.2`, `CVE-2025-2291`, `CVE-2026-19888`)](https://www.pgbouncer.org/changelog.html) — Updated December 15, 2026.
- [PgBouncer GitHub Releases (`1.25.0`–`1.26.2`, `CVE-2025-12819`, `CVE-2026-6664`–`6667`, `CVE-2026-145679`, `CVE-2026-145684`)](https://github.com/pgbouncer/pgbouncer/releases)
- [Cloudflare Hyperdrive Release Notes (2024–2026)](https://developers.cloudflare.com/hyperdrive/platform/release-notes/) — Updated April 21, 2026.
- [Supabase `supavisor` GitHub Repository](https://github.com/supabase/supavisor) & [Supabase Architecture Docs](https://supabase.com/docs/guides/getting-started/architecture) — Updated November 18, 2026.
- [Gold Lapel — Sorting Out the Connection Poolers (PgBouncer vs. Supavisor vs. PgCat vs. Hyperdrive)](https://goldlapel.com/books/you-dont-need-redis/pgbouncer-alternative-comparison) — March 2026.
- [FAUN — Best PostgreSQL Connection Poolers Ranked & Compared (PgBouncer, PgDog, PgCat unmaintained, Supavisor)](https://faun.dev/toolbox/compare-postgresql-connection-poolers/)
- [Panaversity Field Guide — Cloudflare Hyperdrive RLS & `--caching-disabled` Practice](https://agentfactory.panaversity.org/building-ai-workers/business-data-and-retrieval/field-guide-business-data-and-retrieval/) — November 26, 2026.
