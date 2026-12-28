# ZITADEL v3–v4.22.0 (AGPL-3.0, PostgreSQL-Only, Login V2 & Actions V2) & Pocket ID v3 (Passkey-Only OIDC, SCIM & MCP) vs. Keycloak 26.8, Kanidm 1.12 & Ory for `id`, `fleet`, and Homelab (2026)

- **Catalog Lane**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Research Date**: 2026-12-27
- **Status**: Living Research Reference (`Refs #20785`)
- **Primary Targets**: `id` (human identity & passkey OIDC), `fleet` (multi-tenant SaaS & Talos Kubernetes IAM paired with SpiceDB/OpenFGA), homelab (low-footprint self-hosted SSO)
- **Related Catalog Reports**:
  - [Keycloak 26.0–26.8.3: Organizations, Passkeys, FAPI 2.0 & AuthZEN vs. Kanidm & SpiceDB](./keycloak-260-to-2683-2025-2026-organizations-passkeys-fapi2-dpop-authzen-oid4vci-scim-cacheless-ha-and-cves-vs-kanidm-spicedb-and-openfga-for-id-and-fleet-2026.md)
  - [Kanidm 1.5–1.12: Rust IAM, `aws-lc-rs`, RFC 8693 OIDC & TPM `unixd`](./kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md)
  - [Kanidm 1.12 OIDC + SpiceDB/OpenFGA & SPIFFE Auth Boundary](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)
  - [Zanzibar ReBAC Late 2026: SpiceDB 1.57.1, OpenFGA 1.22.1, Permify & Ory Keto 26.2.0](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
  - [OpenID AuthZEN 1.0 Final (2026): PEP/PDP Wire API & Agentic IAM](./openid-authzen-10-final-2026-pep-pdp-wire-api-discovery-batch-search-openfga-cerbos-keycloak-268-spicedb-gaps-and-agentic-iam-for-fleet-and-id-2026.md)
  - [SPIFFE / SPIRE Workload Identity on Kubernetes & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md)

## 1. Executive Summary & Architectural Decision Matrix

Choosing a self-hosted Identity Provider (IdP) in late 2026 sits at the intersection of **database architecture**, **open-source licensing/release cadence**, and **operational footprint**. Two major shifts in 2025–2026 reshaped the self-hosted OIDC landscape alongside Keycloak 26.8 and Kanidm 1.12:

1. **ZITADEL v3 -> v4.22.0 (Mar 2025 – Dec 9, 2026)**: Transitioned from Apache 2.0 to **AGPL-3.0**, **dropped CockroachDB support** (`A-10016`, standardizing exclusively on PostgreSQL), deprecated v3 on August 31, 2026, and split out **Login V2** as a separate Next.js app over its Session API—while maintaining a steady multi-week open-source release cadence (`v4.22.0` on Dec 9, 2026) that contrasts sharply with Ory's slower public OSS cadence (`v26.2.0` on Mar 20, 2026).
2. **Pocket ID v3 (2025–2026)**: Emerged as an **OpenID Connect Certified™**, **passkey-only** (zero-password) OIDC/OAuth 2.0 provider supporting SQLite or PostgreSQL, SCIM user/group sync, ephemeral sign-in sessions, `@pocket-id/ui` components, and a **built-in MCP server**—with a one-way v2 -> v3 upgrade boundary.

| Dimension                               | ZITADEL v4.22.0 (Dec 2026)                                                                           | Pocket ID v3 (2026)                                                                                           | Keycloak 26.8.x                                         | Kanidm 1.12 (Rust)                            | Ory Stack (`v26.2.0` OSS)                                                                |
| :-------------------------------------- | :--------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------ | :-------------------------------------------- | :--------------------------------------------------------------------------------------- |
| **License & OSS Cadence**               | **AGPL-3.0** (from v3, May 2025; commercial exceptions); steady OSS releases (`v4.22.0` Dec 9, 2026) | Open source; rapid v3 feature releases (pin `v2` or `v3`, never `:latest`)                                    | Apache 2.0; high-cadence CNCF/Red Hat releases          | MPL-2.0; active Rust community                | Apache 2.0; OSS releases lagged (`v26.2.0` Mar 20, 2026) vs. private enterprise registry |
| **Database Backing**                    | **PostgreSQL only** (CockroachDB dropped in v3.0.0 `A-10016`)                                        | **SQLite or PostgreSQL**                                                                                      | PostgreSQL (or MySQL/MariaDB)                           | Embedded SQLite-backed store                  | PostgreSQL / MySQL / CockroachDB                                                         |
| **Runtime Footprint**                   | Go event-sourced core + **separate Next.js Login V2** app + Postgres                                 | **Ultra-lightweight single container** (SQLite optional)                                                      | Heavy JVM (Quarkus)                                     | Lightweight Rust binary                       | Modular Go microservices (Kratos, Hydra, Keto, Oathkeeper)                               |
| **Auth / Protocol Strengths**           | Multi-tenant B2B orgs, event-sourced audit log, passkeys/MFA, **Actions V2** HTTP webhooks           | **Passkey-only OIDC Certified™**, SCIM sync, ephemeral sessions, **`@pocket-id/ui`**, **built-in MCP server** | Full enterprise OIDC/SAML/FAPI 2.0/DPoP/AuthZEN/OID4VCI | OIDC + **Linux/SSH/TPM `unixd`** + RFC 8693   | Headless API-first auth + Zanzibar ReBAC (Keto)                                          |
| **Best Fit in `developing-today/code`** | **Multi-tenant B2B `fleet` SaaS if AGPL-3.0 + Postgres + Next.js Login V2 are acceptable**           | **Homelab & personal Talos web-app SSO (zero-password OIDC)**                                                 | **Full-protocol enterprise OIDC/FAPI2/AuthZEN hub**     | **Unified OIDC + Linux/SSH/homelab host IAM** | Avoid for OSS-only velocity; use SpiceDB/OpenFGA for ReBAC                               |

**Bottom-Line Recommendation**:

1. For **homelab and single-tenant Talos web-app SSO** (where Linux/SSH `unixd` is not required), **Pocket ID v3** is the lowest-friction passkey-only OIDC Certified provider—pin the `v3` image tag (never `:latest`) and back up before major upgrades.
2. For **unified homelab + `fleet` infrastructure IAM** (combining OIDC with Linux/SSH/TPM host auth), **Kanidm 1.12** remains the strongest Rust-native choice, paired with **SpiceDB** or **OpenFGA** for fine-grained ReBAC and **SPIFFE/SPIRE** for workload identity.
3. Evaluate **ZITADEL v4.22+** specifically when multi-tenant B2B customer organizations and built-in event-sourced audit trails outweigh the operational cost of running a separate Next.js Login V2 deployment and **AGPL-3.0** compliance—and do **not** plan on running ZITADEL against CockroachDB.

## 2. ZITADEL v3 -> v4.22.0 (2025–2026): Architecture, Licensing & Database Reality

### 2.1 Breaking Transitions: AGPL-3.0 & CockroachDB Removal (`A-10016`)

In March 2025 ([ZITADEL v3 Announcement](https://zitadel.com/blog/zitadel-v3-announcement), [ZITADEL Technical Advisories](https://zitadel.com/docs/support/technical_advisory)), ZITADEL executed two structural pivots:

- **Apache 2.0 -> AGPL-3.0 (v3, May 2025)**: Core server moved to AGPL-3.0 (with commercial license exceptions) to protect sustainability while keeping an active public release cadence.
- **Discontinuation of CockroachDB (`A-10016`, v3.0.0, Mar 31, 2025)**: ZITADEL formally dropped CockroachDB support (with v2.x CRDB maintenance ending Sep 30, 2025) to reduce multi-database testing overhead and optimize its event-sourced projections specifically for **PostgreSQL**. Any `fleet` deployment considering ZITADEL must pair it with PostgreSQL (e.g., CloudNativePG on Talos or AlloyDB/Cloud SQL on GCP), not CockroachDB.

### 2.2 v4 Architecture: Login V2, Actions V2 & Release Cadence (`v4.22.0`)

Released in July 2025 ([Cerbos: Ory vs. ZITADEL, Dec 16, 2026](https://www.cerbos.dev/blog/ory-vs-zitadel)), **ZITADEL v4** became the active long-term line (v3 was deprecated on **August 31, 2026**, and ZITADEL committed to supporting v4 for at least 12 months from July 2026, shipping **`v4.22.0` on December 9, 2026**):

- **Login V2 (Next.js over Session API)**: New v4 installations default to Login V2—a **separate Next.js application** talking to ZITADEL's Session API. Teams can run it as shipped, rebrand it, or build bespoke login screens on the same Session API, but self-hosters must now deploy and patch a Node/Next.js frontend alongside the Go backend.
- **Actions V2**: Replaces older embedded JS scripting limitations with webhook/HTTP callouts to your own endpoints at defined hooks in the login and API lifecycle—cleanly isolating custom business logic into Rust/TypeScript services (e.g., Cloudflare Workers or `fleet` microservices).
- **Governance & Cadence vs. Ory**: Unlike Ory—whose public OSS releases of Kratos, Hydra, Keto, and Oathkeeper paused at `v26.2.0` (March 20, 2026) while enterprise builds shipped more frequently via a private registry—ZITADEL shipped public open-source releases every few weeks throughout 2026.

## 3. Pocket ID v3 (2025–2026): Passkey-Only OIDC, SCIM & Built-In MCP

[**Pocket ID**](https://pocket-id.org/) takes the opposite design philosophy from heavyweight multi-tenant IAM suites: a minimal, **OpenID Connect Certified™** OAuth 2.0 / OIDC provider where **users authenticate exclusively with passkeys (WebAuthn/FIDO2)**—eliminating password storage, credential-stuffing surfaces, and legacy password-reset flows.

Key 2026 milestones in **Pocket ID v3** ([Pocket ID Changelog](https://pocket-id.org/changelog)):

- **One-Way v3 Upgrade Boundary**: The `:latest` container tag moved to **v3**, and **there is no downgrade path from v3 back to v2** without restoring a pre-upgrade backup. Operators must pin major version tags (`v2` or `v3`) and review the migration guide for Docker, SQLite, environment-variable settings, email delivery, plain `http://` callbacks, API usage, and custom claims.
- **Database Flexibility**: Supports **SQLite** (zero external DB dependency for homelab/single-node Talos deployments) as well as **PostgreSQL** for HA setups. Watch lock contention on SQLite single-writer deployments (see [`pocket-id/pocket-id#1274`](https://github.com/pocket-id/pocket-id/issues/1274)).
- **SCIM & Session Controls**: Added SCIM user provisioning with a toggle to **sync SCIM users without groups** (`439dd9d`), **ephemeral sign-in mode** that ends the Pocket ID session immediately after authenticating to an app (`7f4243e`), and up to 12 app tiles on the My Apps launcher (`8635a64`).
- **Embeddable UI & Agentic Ops**: Publishes reusable UI components on npm (`@pocket-id/ui`) so custom dashboards match Pocket ID's look, allows apps to authenticate and call the Pocket ID API on the user's behalf without static API keys, and ships a **built-in MCP server** for AI-assisted user/group administration (which must be tightly gated behind admin authorization in production!).

## 4. Failure Modes & Security Boundaries

1. **Unpinned `:latest` Upgrades in Pocket ID**: Auto-updaters (Watchtower/Renovate/Flux) pulling `latest` will irreversibly migrate v2 -> v3; always pin semver/major tags and take a SQLite/Postgres snapshot beforehand.
2. **Built-In MCP Server Blast Radius**: Pocket ID v3's built-in MCP server can mutate group memberships (e.g., adding users to privileged groups). Disable or isolate the MCP endpoint on any internet-facing `launchpad` or `fleet` instance unless fronted by explicit admin step-up auth and audit logging.
3. **ZITADEL AGPL-3.0 & Next.js Login V2 Surface**: Modifying ZITADEL core triggers AGPL-3.0 source-disclosure obligations for network users; keep customizations external via **Actions V2** webhooks and custom Session API frontends.
4. **Separation of Authentication (IdP) vs. Authorization (ReBAC)**: None of Pocket ID, Kanidm, or ZITADEL replace a Zanzibar ReBAC engine for fine-grained resource graphs. Keep the boundary clean: IdP issues OIDC tokens (human identity), SPIFFE/SPIRE issues workload SVIDs, and **SpiceDB / OpenFGA** evaluates relationship-based permissions (see our [Kanidm + SpiceDB/OpenFGA + SPIFFE boundary report](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)).

## 5. Concrete Recommendations for `id`, `fleet`, and Homelab

1. **Homelab / Personal Talos Cluster**: Deploy **Pocket ID v3** (pinned to `v3`, SQLite on LINSTOR/DRBD or Postgres) for zero-password passkey SSO across web dashboards (Grafana, Argo CD, Xen Orchestra, internal `launchpad` previews), or **Kanidm 1.12** if SSH/Linux host `unixd` auth is also required.
2. **`fleet` Multi-Tenant SaaS**: Compare **Keycloak 26.8** (Apache 2.0, FAPI 2.0, AuthZEN 1.0, Organizations) vs. **ZITADEL v4.22+** (AGPL-3.0, PostgreSQL-only, event-sourced audit log, Actions V2 webhooks). If choosing ZITADEL, deploy on CloudNativePG/PostgreSQL (never CockroachDB) and isolate all custom logic in Actions V2 webhooks.
3. **`id` Local-First & Passkey Flows**: Reuse Pocket ID's passkey-only OIDC ergonomics as a reference for passwordless onboarding, while keeping local-first E2EE key wrapping anchored on WebAuthn PRF and Iroh/UCAN capabilities rather than centralized IdP sessions.

## 6. Primary References

- [ZITADEL v3 Announcement: AGPL-3.0, Streamlined Releases & Discontinuing CockroachDB (Mar 13, 2025)](https://zitadel.com/blog/zitadel-v3-announcement) — Apache 2.0 -> AGPL-3.0 transition, CockroachDB deprecation timeline, and PostgreSQL focus.
- [ZITADEL Technical Advisories (`A-10016`)](https://zitadel.com/docs/support/technical_advisory) — Formal breaking change record dropping CockroachDB support in v3.0.0 (Mar 31, 2025).
- [Cerbos: Ory vs. ZITADEL (Dec 16, 2026)](https://www.cerbos.dev/blog/ory-vs-zitadel) — ZITADEL v4.22.0 (Dec 9, 2026), Login V2 (Next.js Session API), Actions V2, v4 support window, and comparison to Ory OSS `v26.2.0` (Mar 20, 2026).
- [ZITADEL Issue `#10058` / `#10468`](https://github.com/zitadel/zitadel/issues/10058) — Official v3 deprecation date (August 31, 2026).
- [Pocket ID Official Site](https://pocket-id.org/) & [Pocket ID Changelog](https://pocket-id.org/changelog) — OpenID Connect Certified™ passkey-only OIDC/OAuth 2.0, v3 one-way upgrade warning, SQLite/Postgres support, SCIM group-less sync (`439dd9d`), ephemeral sign-in (`7f4243e`), `@pocket-id/ui`, and built-in MCP server.
- [`pocket-id/pocket-id#1274`](https://github.com/pocket-id/pocket-id/issues/1274) — Application lock acquisition edge case on startup/SQLite deployments.
