# Self-Hosted Cloud-Native IAM in Late 2026: FerrisKey `0.10.1`–`0.12.0` (Rust + Cedar + AuthZEN 1.0) vs. Keycloak `26.8.1`, ZITADEL `v3+`, Kanidm `1.12`, and Rauthy for `fleet` and Talos

- **Status**: Living Research Reference (Verified December 2026)
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Primary Issue Reference**: Refs #20785
- **Scope**: Evaluating modern self-hosted OpenID Connect / OAuth 2.0 / SAML 2.0 identity providers for multi-tenant Kubernetes (`Talos` + `CloudNativePG`), comparing Rust newcomer **FerrisKey `0.10.1`–`0.12.0`** (CNCF Sandbox candidate `#547`) against **Keycloak `26.7`–`26.8.1`**, **ZITADEL `v3+`** (AGPL-3.0 + CockroachDB removal), **Kanidm `1.12`**, and **Rauthy** — plus where IdP-embedded policy evaluation stops and dedicated Zanzibar ReBAC (`SpiceDB` / `OpenFGA`) begins.
- **Related Catalog Notes**:
  - [Kanidm 1.5 to 1.12 (2025–2026): Rust IAM, OpenSSL Removal, `aws-lc-rs`, `RFC 8693` OIDC, and TPM `unixd`](./kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md)
  - [Kanidm 1.12 OIDC Plus SpiceDB/OpenFGA and SPIFFE Auth Boundary for `fleet` and Homelab](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)
  - [Cedar Policy v4 to v4.12 (2025–2026): CNCF Sandbox, Cedarling Wasm/Android, and Hybrid ReBAC](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)
  - [OpenFGA 1.15 to Late 2026: Querier AST CVEs, Modular Models, and AuthZEN](./openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026.md)
  - [Zanzibar ReBAC Late 2026: SpiceDB 1.57.1, OpenFGA 1.22.1, Permify 1.7.6, Ory Keto 26.2.0](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
  - [AuthZed SpiceDB Materialize and OpenFGA AuthZEN (2026 Refresh)](./authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md)

## 1. Executive Summary

The self-hosted IAM landscape shifted materially between mid-2025 and December 2026 across licensing, database convergence, and Rust alternatives to the JVM:

1. **PostgreSQL Won as the Default IAM Backing Store**: **ZITADEL `v3`** (May 2025) discontinued CockroachDB support (v2.x maintenance ended Sept 30, 2025) to standardize exclusively on PostgreSQL — while simultaneously relicensing its server from Apache-2.0 to **AGPL-3.0** ([ZITADEL v3 Announcement](https://zitadel.com/blog/zitadel-v3-announcement); [Cerbos, Dec 16, 2026](https://www.cerbos.dev/blog/ory-vs-zitadel)). Both **Keycloak `26.x`** and **FerrisKey** likewise treat PostgreSQL as the primary production store.
2. **Keycloak `26.7`–`26.8.1` Closed Major Multi-Tenant & Ops Gaps**: Keycloak shipped GA **Organizations** (`26.0`), **Fine-Grained Admin Permissions for Organizations** (`26.7`), **SCIM API** enabled by default (`26.8.0`, Oct 2026), **Declarative Admin API v2** with OpenAPI and `KeycloakOIDCClient`/`KeycloakSAMLClient` CRDs (`26.7`), preview **stateless multi-cluster HA without external Infinispan** (`26.7`), and **FAPI 2.0 Final** compliance ([Keycloak Release Notes, Dec 21, 2026](https://www.keycloak.org/docs/latest/release_notes/index.html); [Skycloak Guide](https://skycloak.io/blog/what-is-keycloak-complete-guide/)). Its remaining friction is JVM memory floor (`530+ MiB` RSS) and a quarterly upgrade treadmill.
3. **FerrisKey `0.10.1`–`0.12.0` Emerged as an Apache-2.0 Rust Keycloak-Compatible Alternative**: Created in March 2025 (`0.12.0` shipped Dec 5, 2026; CNCF Landscape `cncf/landscape#5206` Oct 19, 2026; CNCF Sandbox candidate [`cncf/sandbox#547`](https://github.com/cncf/sandbox/issues/547)), FerrisKey delivers multi-tenant realms, OIDC/OAuth 2.0, SAML 2.0 IdP, Keycloak-compatible OIDC issuer URLs, and optional **Cedar + AuthZEN 1.0** evaluation under pure **Apache-2.0** (no CLA, no enterprise tier). However, it is **pre-1.0 with monthly breaking minor releases and no external security audit yet** — making it a strong staging/watch-list candidate rather than a production drop-in today.

For `developing-today/code`, keep **Kanidm `1.12`** for homelab/infrastructure SSO (passkeys, TPM `unixd`, LDAP/RADIUS, `aws-lc-rs`, zero JVM) paired with **SpiceDB/OpenFGA** for fine-grained ReBAC, use **Keycloak `26.8.x`** only if enterprise B2B SaaS multi-tenant SAML/SCIM/FAPI 2.0 is needed immediately, and track **FerrisKey** until its first external security audit and `1.0` stability commitment.

## 2. Late-2026 Self-Hosted IAM Comparison Matrix

| Identity Provider | Language / Runtime | License (Dec 2026) | Persistence & HA | Protocol & AuthZ Scope | Maturity & Key Caveat |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Keycloak `26.8.1`** | Java / Quarkus (JVM) | Apache-2.0 (CNCF Incubating) | PostgreSQL + Infinispan (preview stateless HA in `26.7+`) | Full OIDC, OAuth 2.0, FAPI 2.0 Final, SAML 2.0 + SLO/step-up, SCIM (default in `26.8`), Organizations | Battle-tested gold standard; `530–823 MiB` pod RSS and quarterly upgrade treadmill. |
| **FerrisKey `0.12.0`** | Rust (no JVM, no distributed cache) | **Apache-2.0 only** (no CLA, no open-core tier) | PostgreSQL only; read-only rootfs (`100 MiB` `/tmp`) | Multi-tenant realms, OIDC, OAuth 2.0, SAML 2.0 IdP, MFA, Keycloak migration import, optional **Cedar + AuthZEN 1.0** (`0.10+`, service accounts) | Pre-1.0 (`0.10.1` -> `0.12.0` in 5 weeks), **no external security audit yet**, critical cross-realm fix `GHSA-v2hq-9v44-43ff` (`0.8.0`). |
| **Kanidm `1.12`** | Rust (`aws-lc-rs`) | MPL-2.0 | Embedded SQLite + replication | OIDC (`RFC 8693`), passkeys/WebAuthn, LDAPS, RADIUS, UNIX/SSH (`unixd` + TPM) | Best fit for `fleet`/homelab infra & Linux/SSH auth; lacks SAML 2.0 IdP and B2B multi-realm SaaS Organizations. |
| **ZITADEL `v3+`** | Go | **AGPL-3.0** (server relicensed May 2025; SDKs carved out) | **PostgreSQL only** (CockroachDB dropped in v3) | B2B multi-tenant Organizations, event-sourced audit trail, OIDC, SAML, passkeys | Strong B2B UX, but AGPL-3.0 copyleft requires source disclosure for modified SaaS deployments. |
| **Rauthy** | Rust | Apache-2.0 | Embedded **Hiqlite** (Raft SQLite) or PostgreSQL | Single-realm OIDC, OAuth 2.0, passkeys, Linux PAM | Ultra-low footprint single-realm OIDC; no multi-tenant realms or SAML 2.0 IdP. |

*Sources: [CNCF Sandbox `#547` (FerrisKey)](https://github.com/cncf/sandbox/issues/547), [FerrisKey Technical Review](https://github.com/ferriskey/ferriskey/blob/main/docs/cncf/general-technical-review.md), [Keycloak Release Notes (Dec 21, 2026)](https://www.keycloak.org/docs/latest/release_notes/index.html), [ZITADEL v3 Announcement](https://zitadel.com/blog/zitadel-v3-announcement), [Cerbos (Dec 16, 2026)](https://www.cerbos.dev/blog/ory-vs-zitadel).*

## 3. Benchmark Analysis: FerrisKey `0.10.1` vs. Keycloak `26.8.1`

> **Benchmark Provenance Note (Vendor / Project-Authored Benchmark)**: The numbers below are published by the FerrisKey project ([FerrisKey Benchmarks](https://docs.ferriskey.rs/en/kubernetes/benchmarks)) comparing FerrisKey `0.10.1` (`ace8c1a`) against Keycloak `26.8.1` on the same Kubernetes cluster and PostgreSQL instance (1,000 users, 6 endpoints). FerrisKey explicitly discloses two important caveats: (1) load generator, IdP, and PostgreSQL shared a single 8-vCPU host (so relative deltas matter more than absolute RPS), and (2) FerrisKey enabled two **non-default** flags introduced in `0.10.1`: `REFRESH_TOKEN_FORMAT=opaque` and **`REFRESH_TOKEN_COMMIT=async`** (`synchronous_commit=off` in PostgreSQL).

| Endpoint / Resource | FerrisKey `0.10.1` (Project Bench) | Keycloak `26.8.1` (Project Bench) | Takeaway |
| :--- | :--- | :--- | :--- |
| **Pod Working-Set Memory** | Up to **`618 MiB`** (starts low) | `530–823 MiB` (never below `530 MiB`) | Modest RAM savings under sustained load; much faster cold start. |
| **`jwks`** | `1.7x–6x` less CPU; p99 `<5.2 ms` | Higher CPU; p99 `<5.2 ms` | Rust wins decisively on stateless/cached M2M key fetches. |
| **`refresh` (`800 req/s`, rotation on)** | **`5.7 ms`** p95, `~40%` less CPU (isolated `206 ms` p99 spike at 400 req/s) | `14.5 ms` p95 (tops out at `1,766 req/s`) | Caveat: FerrisKey used `synchronous_commit=off` (`REFRESH_TOKEN_COMMIT=async`). |
| **`client_credentials` (`800–1,600 req/s`)** | Lower median & CPU; p99 `65.6 ms` (`800`) / `25.6 ms` (`1,600`) | **p99 `<7 ms`** | Keycloak's mature connection/cache paths hold tighter p99 tails. |
| **`password` (`160 req/s`)** | `87 ms` p95 (peak `3.14` cores) | **`32 ms` p95** (saturates `~155 req/s`) | Human login tail latency still favors Keycloak. |
| **`userinfo` (`6,400 req/s`)** | `12.1 ms` p99 (`1.55` cores) | **`3.7 ms` p99 (`1.29` cores)** | Keycloak overtakes FerrisKey above `1,600 req/s`. |

## 4. Security Posture, Architectural Boundaries & Failure Modes

- **Cross-Realm Isolation Ratchet (`GHSA-v2hq-9v44-43ff`)**: FerrisKey published one critical cross-realm advisory fixed in `0.8.0` (CVE pending assignment as of Oct 2026) and responded with a strong engineering pattern: `realm_scope_ratchet_test.rs` freezes the allow-list of source files permitted to resolve a realm manually so all other code paths must go through the scoped resolver ([FerrisKey Technical Review](https://github.com/ferriskey/ferriskey/blob/main/docs/cncf/general-technical-review.md)). Secure defaults include mandatory PKCE for public clients (`RFC 7591` & admin console), Argon2id password hashing, 12-char minimum password policy, 10-attempt/15-min lockout, and HttpOnly/SameSite=Lax cookies.
- **Do Not Confuse IdP-Embedded Cedar/AuthZEN with Full ReBAC**: FerrisKey `0.10+` lets a realm store **Cedar** policies and answer **AuthZEN 1.0** evaluation calls (service accounts only, off by default) over the users, groups, roles, and organizations already inside the IdP. That is useful for coarse service-account or tenant-role checks, but **does not replace Zanzibar ReBAC (`SpiceDB` / `OpenFGA`)** for arbitrary object-level relationship graphs (documents, folders, shared `id` workspaces).
- **Async Refresh Token Commit Risk**: Enabling `REFRESH_TOKEN_COMMIT=async` (`synchronous_commit=off`) improves benchmark throughput on token rotation, but risks **refresh-token replay windows across PostgreSQL primary crash/failover** — keep synchronous commits enabled in security-sensitive `id`/`launchpad` deployments.

## 5. Concrete Relevance to `developing-today/code`

1. **Keep Kanidm `1.12` as the Primary Homelab / Talos Infrastructure IdP**: Kanidm covers passkeys, SSH/UNIX `unixd`, TPM integration, and OIDC with zero JVM overhead and a mature Rust codebase.
2. **Use Keycloak `26.8.x` (on CloudNativePG) If Multi-Tenant B2B SAML/SCIM Is Required Now**: Organizations + Fine-Grained Admin Permissions + default SCIM + FAPI 2.0 Final make `26.8.x` the only audited, production-ready choice today if `launchpad` or `fleet` needs enterprise customer federation immediately.
3. **Track FerrisKey for Future Zero-JVM Multi-Tenant OIDC/SAML**: FerrisKey's read-only rootfs, PostgreSQL-only state (matching our Talos CloudNativePG stack), Apache-2.0 license, and Keycloak-compatible issuer URLs make it an ideal future replacement once it completes an **independent third-party security audit**, ships a tagged `ferriskey-operator`, and stabilizes past pre-1.0.

## 6. Open Questions & Follow-Up Verification

1. **Monitor FerrisKey External Audit & CNCF Sandbox Vote**: Re-evaluate FerrisKey after CNCF TOC Sandbox decision (`cncf/sandbox#547`) and first independent security audit.
2. **Test Keycloak `26.7+` Stateless Multi-Cluster HA on CloudNativePG**: Verify whether Keycloak's preview Infinispan-free mode eliminates split-brain cache headaches on Talos Kubernetes before adopting it in staging.
3. **Queue Next Lane 4 Follow-Up**: Deep dive into **ClickHouse `pg_clickhouse` & Crunchy/Snowflake `pg_lake`** (Iceberg on Cloudflare R2) vs. **DuckLake 1.1** for PostgreSQL-to-lakehouse analytics.

## 7. References

1. [GitHub — `cncf/sandbox#547`: `[Sandbox] FerrisKey` (Nov 1, 2026)](https://github.com/cncf/sandbox/issues/547) — Project governance, Apache-2.0 license, Cedar/AuthZEN 1.0 scope, maintainer metrics, and known audit gaps.
2. [FerrisKey Docs — Benchmarks (`0.10.1` vs. Keycloak `26.8.1`)](https://docs.ferriskey.rs/en/kubernetes/benchmarks) — Project-authored 6-endpoint Kubernetes/PostgreSQL benchmark and methodology caveats.
3. [GitHub — `ferriskey/ferriskey`: CNCF General Technical Review (Updated Dec 5, 2026)](https://github.com/ferriskey/ferriskey/blob/main/docs/cncf/general-technical-review.md) — Release cadence through `0.12.0`, read-only rootfs, `GHSA-v2hq-9v44-43ff` cross-realm ratchet tests, and secure defaults.
4. [Keycloak Official Release Notes (Dec 21, 2026)](https://www.keycloak.org/docs/latest/release_notes/index.html) — SCIM API, preview multi-cluster HA without external caches, Declarative Admin API v2, and Fine-Grained Admin Permissions for Organizations.
5. [Skycloak — What is Keycloak? Complete Guide (Updated Oct 2026)](https://skycloak.io/blog/what-is-keycloak-complete-guide/) — `26.0`–`26.8.0` milestone summary (Organizations GA, SCIM default, `26.7` stateless HA preview, quarterly upgrade cadence).
6. [ZITADEL Blog — Zitadel v3: AGPL License, Streamlined Releases, and Platform Changes (Mar 13, 2025)](https://zitadel.com/blog/zitadel-v3-announcement) — Transition to AGPL-3.0 and discontinuation of CockroachDB support in favor of PostgreSQL.
7. [Cerbos Blog — Ory vs ZITADEL (Dec 16, 2026)](https://www.cerbos.dev/blog/ory-vs-zitadel) — Confirmation of ZITADEL v3 AGPL-3.0 server licensing and SDK carve-outs.
