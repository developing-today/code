# Keycloak 26.0–26.8.3 (2024–2026): Organizations, Passkeys, FAPI 2.0 + DPoP, AuthZEN 1.0, OID4VCI/VP, SCIM, Cacheless HA, and 2026 CVEs vs. Kanidm + SpiceDB / OpenFGA / Cedar for `id`, `fleet`, and `launchpad`

- **Catalog Lane**: `databases-authz-infra` (Research Library Lane 4)
- **Last Verified**: 2026-12-27
- **Primary Upstream Release Floor**: Keycloak `26.8.3` (December 2026; mandatory security floor over `26.8.2` due to `CVE-2026-127227`)
- **Primary Sources**:
  - [Keycloak 26.0.0 Release Blog (Oct 4, 2024)](https://www.keycloak.org/2024/10/keycloak-2600-released)
  - [Keycloak 26.1.0 Release Blog (Jan 15, 2025)](https://www.keycloak.org/2025/01/keycloak-2610-released)
  - [Keycloak 26.4.0 Release Blog (Sept 30, 2025)](https://www.keycloak.org/2025/09/keycloak-2640-released)
  - [Keycloak 26.7.0 Release Blog (July 9, 2026)](https://www.keycloak.org/2026/07/keycloak-2670-released)
  - [Keycloak 26.8.x Latest Release Notes (Dec 2026)](https://www.keycloak.org/docs/latest/release_notes/index.html)
  - [Keycloak GitHub Releases & Advisories](https://github.com/keycloak/keycloak/releases)
  - [Keycloak Issue #56244 (`CVE-2026-127227`, Dec 15, 2026)](https://github.com/keycloak/keycloak/issues/56244)
- **Related Catalog Notes**:
  - [Kanidm 1.5 to 1.12 (2025–2026): Rust IAM, OpenSSL Removal, `aws-lc-rs`, RFC 8693 OIDC, and TPM `unixd`](./kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md)
  - [Kanidm 1.12 OIDC + SpiceDB / OpenFGA and SPIFFE Auth Boundary for `fleet` and Homelab](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)
  - [OpenID AuthZEN 1.0 Final (2026): PEP/PDP Wire API, Discovery, Batch/Search, OpenFGA, Cerbos, Keycloak 26.8, SpiceDB Gaps, and Agentic IAM](./openid-authzen-10-final-2026-pep-pdp-wire-api-discovery-batch-search-openfga-cerbos-keycloak-268-spicedb-gaps-and-agentic-iam-for-fleet-and-id-2026.md)
  - [SpiceDB v1.46 to v1.56 (2025–2026): Composable Schemas, Unified Storage, Distributed Query Planner, Operator v1.27, and Materialize GA](./spicedb-v146-to-v156-2025-2026-composable-schemas-unified-storage-distributed-query-planner-operator-v127-and-materialize-ga-2026.md)
  - [OpenFGA (CNCF Incubating, 2025–2026): Zanzibar ReBAC, AuthZEN Standard, Rust SDK Roadmap, and SpiceDB Comparison](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md)
  - [Cedar Policy v4 to v4.12 (2025–2026): CNCF Sandbox, Cedarling WASM/Android, SymCert, and Hybrid ReBAC vs. OPA / SpiceDB](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)

---

## 1. Executive Summary

Between **Keycloak `26.0.0` (October 2024)** and **`26.8.3` (December 2026)**, Keycloak evolved from a heavy, Infinispan-tethered enterprise OIDC/SAML broker into a cloud-native identity control plane with **Organizations multi-tenancy (GA)**, **Passkeys (supported)**, **FAPI 2.0 Final + DPoP (supported)**, **AuthZEN 1.0 single & batch evaluation (`--features=authzen`)**, **Federated Client Authentication for external OIDC and Kubernetes Service Accounts (supported; SPIFFE preview)**, **JWT Authorization Grant (`RFC 7523`, supported)**, **SCIM API (preview)**, **OID4VCI/OID4VP with HAIP Attestation-Based Client Auth (experimental)**, and **simplified multi-cluster HA without external caches (preview)** built on default **persistent user sessions**, **`jdbc-ping`**, and **OpenJDK 21 Virtual Threads**.

For **`developing-today/code`** (`id`, `fleet`, `launchpad` on Talos Kubernetes), Keycloak `26.8.3+` is **not** a drop-in replacement for the lean Rust-native **Kanidm `1.12` + SpiceDB/OpenFGA + Cedar** stack on single-tenant homelab or core `id` infrastructure: Keycloak still carries a JVM runtime footprint, relational DB session I/O, and a high-velocity enterprise attack surface demonstrated by three notable 2026 CVEs (`CVE-2026-14613`, `CVE-2026-93999`, and the December 15, 2026 post-broker account takeover `CVE-2026-127227`). However, if `launchpad` or `fleet` ever requires **B2B multi-tenant customer organizations with self-service SAML/OIDC enterprise IdP brokering, SCIM user provisioning, FAPI 2.0 + DPoP compliance, or Verifiable Credentials (OID4VCI/VP)**, Keycloak `26.8.3+` now covers those standards natively without custom glue—while still delegating fine-grained relationship authorization (ReBAC) to **SpiceDB** or **OpenFGA** (or bridging via **AuthZEN 1.0**).

---

## 2. Release Evolution Matrix (`26.0.0` – `26.8.3`)

| Release                 | Date          | Headline Capabilities & Support Tier                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Operational / Security Impact                                                                                                                                     |
| :---------------------- | :------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`26.0.0`**            | Oct 4, 2024   | **Organizations** (GA / supported); **Persistent User Sessions** enabled by default; `keycloak.v2` login theme with auto dark mode; active-active multi-site HA; dedicated admin bootstrap/recovery CLI; decoupled client library releases (`keycloak-admin-client`, `keycloak-authz-client`, `keycloak-policy-enforcer`).                                                                                                                                                                                                                                                                                        | User sessions survive Keycloak and Infinispan upgrades in the relational DB; eliminates the historical "in-memory session wipe on rolling restart" cliff.         |
| **`26.1.0`**            | Jan 15, 2025  | **`jdbc-ping`** becomes default cluster discovery transport (replacing UDP multicast); **OpenJDK 21 Virtual Threads** enabled automatically for embedded Infinispan and JGroups thread pools; **OpenTelemetry Tracing** supported & enabled by default; Minimum ACR Value per OIDC client; experimental OID4VCI updates.                                                                                                                                                                                                                                                                                          | Works out of the box in Kubernetes/cloud networks without multicast (Operator retains `kubernetes` stack); Virtual Threads trim JVM thread-stack memory overhead. |
| **`26.4.0`**            | Sept 30, 2025 | **Passkeys** supported (conditional & modal WebAuthn UIs); **FAPI 2.0 Final** supported (`fapi-2-dpop-security-profile`, `fapi-2-dpop-message-signing`); **DPoP** supported across all bearer-protected endpoints (including Admin/Account REST APIs, `dpop_jkt`, optional refresh-token-only DPoP for public clients); FIPS 140-2 **EdDSA** (Bouncy Castle `2.1.x`); **Federated Client Auth** (preview: SPIFFE JWT SVIDs, K8s Service Accounts, external OIDC); Operator multi-AZ + split-brain detection.                                                                                                      | Eliminates custom WebAuthn/DPoP shims; brings sender-constrained tokens to both user sessions and admin automation.                                               |
| **`26.7.0`**            | July 9, 2026  | **SCIM API** (preview) for automated user provisioning; **Simplified multi-cluster HA without external caches** (preview); **Identity Brokering API V2** (confidential clients only, client-level IdP allow list, POST JSON, optional session-based token storage; V1 deprecated); HAProxy/Traefik reverse proxy blueprints; SAML step-up auth.                                                                                                                                                                                                                                                                   | Directly attacks Keycloak's largest operational tax—maintaining an external Infinispan Data Grid cluster across regions/clusters.                                 |
| **`26.8.x` / `26.8.3`** | Dec 2026      | **AuthZEN 1.0** single & batch evaluation (`--features=authzen`); **JWT Authorization Grant (`RFC 7523`)** promoted to supported; **Federated Client Auth** promoted to supported for external OIDC + **Kubernetes Service Accounts** (OAuth SPIFFE remains preview while draft); **OID4VCI & OID4VP** (experimental) with Admin UI/REST config, HAIP `client-auth-abca`, `oid4vc-vci-preauth-code`, configurable `vc.refresh_interval_in_seconds`; Operator Service name/port override; `26.8.3` PAR discovery flag fix + SAML `OneTimeUse` replay protection (1-hour default window) + `CVE-2026-127227` patch. | Makes `26.8.3` the strict minimum production baseline; adds standardized PEP/PDP interop and secretless K8s workload client auth.                                 |

---

## 3. Deep Dive: Standards, Protocol Upgrades & Multi-Tenancy

### 3.1 Organizations (B2B Multi-Tenancy, GA since `26.0.0`)

Historically, running B2B multi-tenancy on Keycloak forced an awkward choice: either spin up hundreds of realms (blowing up heap, cache metadata, and upgrade latency) or bolt custom tenant attributes onto groups. **Organizations** solves this inside a single realm:

- Associates email domains, member lists, and tenant-specific external Identity Providers (SAML/OIDC) with an Organization entity.
- Routes users automatically to their tenant IdP based on email domain during login while keeping realm-wide client registrations, themes, and policies centralized.
- Pairs cleanly with **Identity Brokering API V2 (`26.7.0`)**, which restricts brokering to confidential clients, adds per-client IdP allow lists, moves to `POST` JSON payloads, and supports session-based token storage (deprecating V1).

### 3.2 Passkeys, FAPI 2.0 Final, and Universal DPoP (`26.4.0`)

- **Passkeys**: Supported out of the box with both conditional UI (autofill) and modal WebAuthn flows, closing the UX gap with Rust-native passkey-first IdPs like Kanidm.
- **FAPI 2.0 Final**: Ships built-in client policies (`fapi-2-dpop-security-profile` and `fapi-2-dpop-message-signing`) validated against the OpenID FAPI 2.0 conformance suite.
- **DPoP (`RFC 9449`)**: Supported across all bearer-protected endpoints—including Keycloak's own **Admin REST API** and **Account REST API**—with `dpop_jkt` binding and an optional refresh-token-only DPoP mode for public clients (mobile/SPA) where binding every access token is impractical.
- **FIPS 140-2 EdDSA**: Enabled via Bouncy Castle `2.1.x`, letting high-assurance deployments standardize on Ed25519/EdDSA without leaving FIPS mode.

### 3.3 AuthZEN 1.0 (`26.8.x`) — Interoperability Boundary, Not a Zanzibar Replacement

Enabling `--features=authzen` exposes **OpenID AuthZEN 1.0** single-decision and batch evaluation endpoints backed by Keycloak's Authorization Services.

- **What it unlocks**: Any AuthZEN-compliant PEP (API gateway, Envoy filter, or `fleet`/`id` service middleware) can query Keycloak with a standard JSON payload instead of proprietary UMA/Keycloak policy-enforcer SDKs.
- **What it does _not_ replace**: Keycloak's internal policy engine is RBAC/ABAC/resource-scoped, not a Google Zanzibar distributed graph store. It lacks sub-millisecond transitive graph traversal, Zookie/ZedToken causality guarantees, and high-fanout reverse-index lookups (`LookupResources` / `LookupSubjects`). As documented in [OpenID AuthZEN 1.0 Final (2026)](./openid-authzen-10-final-2026-pep-pdp-wire-api-discovery-batch-search-openfga-cerbos-keycloak-268-spicedb-gaps-and-agentic-iam-for-fleet-and-id-2026.md), use AuthZEN as the wire contract while keeping **SpiceDB** or **OpenFGA** as the relationship PDP and **Cedar** for local stateless policy evaluation.

### 3.4 Secretless Workload Auth: Federated Client Auth & RFC 7523 (`26.4.0` → `26.8.x`)

- **Promoted to Supported in `26.8.x`**: **Federated Client Authentication** for external OIDC issuers and **Kubernetes Service Accounts**, plus **JWT Authorization Grant (`RFC 7523`)**.
- **Preview in `26.8.x`**: **OAuth SPIFFE Client Authentication** (JWT SVIDs) remains in preview pending upstream IETF/OpenID draft finalization.
- **Practical impact for Talos K8s**: Services in `fleet` or `launchpad` can authenticate to Keycloak as OAuth clients using projected Kubernetes Service Account JWTs (`bound service account tokens`) instead of static `client_secret` values stored in Kubernetes Secrets.

### 3.5 SCIM API (`26.7.0` Preview) & OID4VCI / OID4VP (`26.8.x` Experimental)

- **SCIM API (preview)**: Enables automated lifecycle provisioning (create/update/deactivate users and memberships) from enterprise HRIS/IdP directories (Okta, Entra ID, Google Workspace)—a hard requirement for enterprise B2B SaaS customers that Kanidm does not natively ship.
- **OID4VCI & OID4VP (experimental)**: `26.8.x` adds full Admin UI and REST configuration, **HAIP** conformance via `client-auth-abca` (Attestation-Based Client Authentication), `oid4vc-vci-preauth-code`, and configurable `vc.refresh_interval_in_seconds` (defaulting to `min(7 days, credential lifetime)`). Treat as experimental/staging-only until promoted to supported.

---

## 4. Architecture & Operations on Talos Kubernetes

### 4.1 Shedding the External Infinispan Tax

Historically, running Keycloak in multi-cluster or multi-AZ HA meant operating an external Infinispan Data Grid cluster alongside PostgreSQL—a significant operational burden on lean bare-metal/Talos clusters. Three `26.x` shifts dramatically simplify this topology:

1. **Persistent User Sessions by default (`26.0.0`)**: Session state lives durably in PostgreSQL/CockroachDB, surviving rolling pod restarts and upgrades.
2. **`jdbc-ping` default + JDK 21 Virtual Threads (`26.1.0`)**: Cluster discovery uses the existing relational database table rather than UDP multicast (while the Keycloak Operator retains the `kubernetes` JGroups stack for single-cluster K8s), and Virtual Threads reduce embedded Infinispan/JGroups memory overhead.
3. **Simplified Multi-Cluster HA without External Caches (`26.7.0`, preview)**: Eliminates the external Infinispan cluster requirement for active-active multi-cluster topologies by coordinating state through the database and lightweight cache invalidation. Pair with the `26.4.0` Operator multi-AZ + split-brain detection and `26.8.x` Operator Service name/port overrides.

### 4.2 2026 Security Posture & Mandatory Patch Velocity

Keycloak's breadth of protocol parsers (OIDC, SAML, broker flows, token exchange, admin permissions, SCIM, OID4VCI) translates directly into a wider CVE surface than minimalist Rust IdPs:

| Advisory              | Upstream Ref            | Fixed In                           | Impact & Operational Takeaway                                                                                                                                            |
| :-------------------- | :---------------------- | :--------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`CVE-2026-14613`**  | `#50616`                | `26.6.3`                           | Fine-Grained Admin Permissions flaw; keep admin REST APIs network-isolated and DPoP-bound.                                                                               |
| **`CVE-2026-93999`**  | `#53074`                | `26.7.2`                           | Token-exchange refresh continuation flaw; restrict token exchange strictly to explicit confidential clients.                                                             |
| **`CVE-2026-127227`** | `#56244` (Dec 15, 2026) | `26.8.3` (backported to `26.6.10`) | **Account takeover in post-broker login flow** affecting `26.8.2`. Any deployment using external IdP brokering or Organizations must treat **`26.8.3`** as a hard floor. |

Additionally, `26.8.3` hardens identity brokering by enforcing **SAML `OneTimeUse` assertion replay protection** (default 1-hour in-memory window) and ensuring PAR discovery metadata strictly respects the `par` feature flag.

---

## 5. Comparison: Keycloak `26.8.3+` vs. Kanidm `1.12` + SpiceDB / OpenFGA / Cedar

| Dimension                           | Keycloak `26.8.3+`                                                                                                                                                               | Kanidm `1.12` + SpiceDB / OpenFGA / Cedar                                                                                                                  |
| :---------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Runtime & Footprint**             | JVM (Quarkus + JDK 21 Virtual Threads) + PostgreSQL; ~512 MiB–2 GiB RAM per replica.                                                                                             | Rust native binaries (`kanidmd`, `spicedb`/`openfga`, embedded Cedar); tens of MiB RAM, fast cold start, zero GC pauses.                                   |
| **Core Strength**                   | Enterprise B2B multi-tenancy (**Organizations**), SAML/OIDC brokering, **SCIM (preview)**, **FAPI 2.0 + DPoP**, **OID4VCI/VP (experimental)**, **K8s SA Federated Client Auth**. | Lean homelab/infra IAM, Passkey/WebAuthn-first UX, TPM-backed Linux `unixd`/SSH/PAM, `aws-lc-rs` crypto, and dedicated Zanzibar ReBAC + Cedar ABAC.        |
| **Fine-Grained AuthZ**              | Resource-scoped RBAC/ABAC + **AuthZEN 1.0 (`--features=authzen`)**; no Zanzibar graph or Zookie causality.                                                                       | **SpiceDB** (composable schemas, distributed query planner, Materialize) or **OpenFGA** (native AuthZEN) + **Cedar** (local WASM/Android/Rust evaluation). |
| **Linux / SSH / Homelab Host Auth** | Not native (requires external PAM/SSSD OIDC bridges).                                                                                                                            | First-class (`kanidm-unixd`, SSH keys, POSIX groups, TPM integration).                                                                                     |
| **Patch & CVE Velocity**            | High (broad protocol surface; e.g., `CVE-2026-127227` required urgent Dec 2026 patch to `26.8.3`).                                                                               | Smaller attack surface (strictly scoped Rust codebase, no SAML/XML parser stack).                                                                          |

---

## 6. Architectural Recommendations for `id`, `fleet`, and `launchpad`

1. **Keep Kanidm `1.12` + SpiceDB/OpenFGA + Cedar as the default for `id` and `fleet` internal infrastructure**:
   - Homelab/Talos operator login, Linux host `unixd`/SSH, and internal service-to-service AuthN/AuthZ benefit massively from Kanidm's tiny Rust footprint and lack of SAML/JVM complexity.
   - Fine-grained authorization for `fleet` resources and multi-tenant data graphs belongs in **SpiceDB** (or **OpenFGA** if AuthZEN-native ReBAC is preferred), paired with **Cedar** for stateless edge/client checks.
2. **Adopt Keycloak `26.8.3+` selectively if/when `launchpad` adds B2B enterprise customer tenants**:
   - Trigger criteria: customers require self-service SAML 2.0 / OIDC enterprise IdP brokering per tenant (**Organizations**), **SCIM** directory sync, **FAPI 2.0 + DPoP**, or **OID4VCI/VP** verifiable credential issuance.
   - Deployment baseline on Talos Kubernetes: pin **`>=26.8.3`**, run via the **Keycloak Operator** with PostgreSQL (`jdbc-ping` or Operator `kubernetes` stack, persistent sessions enabled), authenticate internal `launchpad` backend clients with **Kubernetes Service Account Federated Client Auth** (no static client secrets), enforce **DPoP** on Admin APIs, and isolate `/admin` behind internal ingress/Tailscale.
   - Even if Keycloak handles B2B AuthN/brokering for `launchpad`, **do not** overload Keycloak Authorization Services with relational graph permissions—use Keycloak for identity/org claims (and optionally AuthZEN federation) while keeping **SpiceDB/OpenFGA** as the canonical ReBAC PDP.
3. **Track two upstream promotions before relying on them in production**:
   - **Simplified multi-cluster HA without external caches** (`26.7.0` preview) and **SCIM API** (`26.7.0` preview) graduating to Supported.
   - **OAuth SPIFFE Client Authentication** (`26.8.x` preview) graduating to Supported to unify with `fleet`'s SPIRE/SPIFFE workload identity boundary.
