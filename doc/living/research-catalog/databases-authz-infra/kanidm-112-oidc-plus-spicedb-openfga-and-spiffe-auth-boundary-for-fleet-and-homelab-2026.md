# Kanidm `1.12` OIDC + SpiceDB/OpenFGA & SPIFFE Auth Boundary for `fleet` & Homelab

- **Revision**: `r2` (promoted primary-source architecture synthesis)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`lane4-b047`)
- **Date**: `2026-12-27`
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Consolidating human login, workload mTLS, and fine-grained object permissions into a single identity server creates severe coupling, token bloat, and operational fragility. A cleaner three-plane security boundary for `developing-today/code` separates: (1) **Human & Host Authentication** in **Kanidm `1.12.x`** (Passkeys/WebAuthn, OIDC with AES-256-GCM, RFC 8693 Token Exchange for service accounts, and TPM-backed `kanidm-unixd` PAM/SSH), (2) **Workload-to-Workload Authentication** in **SPIFFE/SPIRE** (short-lived X.509 SVIDs and JWT-SVIDs across Talos/Kubernetes and `fleet` services), and (3) **Fine-Grained Relationship Authorization (ReBAC)** in **SpiceDB** or **OpenFGA** (Zanzibar-style object-level tuples with causal consistency tokens, supplemented by OPA/Rego for stateless request policies).

This article defines the exact trust handoffs, token lifecycles, failure modes, and performance trade-offs across all three planes so Kanidm stays lean, east-west service traffic eliminates static client secrets, and authorization checks remain fast and causally consistent.

## 2. Architecture, History & Evolution

### 2.1 Kanidm `1.12.x` as the Human & Host IdP

Kanidm `1.12.0` (released `2026-11-01`, with patch `1.12.4` on `2026-12-15`, MPL-2.0) matured its Rust-native IAM stack for homelab and small-fleet deployments ([Kanidm Releases](https://github.com/kanidm/kanidm/releases), [Kanidm `RELEASE_NOTES.md`](https://github.com/kanidm/kanidm/blob/master/RELEASE_NOTES.md), [`kanidm_client` on lib.rs](https://lib.rs/crates/kanidm_client)):

- **OAuth2/OIDC hardening**: `1.12.0` upgraded OAuth2 token encryption from AES-128-GCM to **AES-256-GCM**, added self-service account signup (`#4625`), documented OAuth2 signing key rotation (`#4588`), and enforced explicit consent on `localhost` redirect URIs (`#4516`) ([Kanidm `RELEASE_NOTES.md`](https://github.com/kanidm/kanidm/blob/master/RELEASE_NOTES.md)).
- **Service-account ergonomics**: Builds on RFC 8693 Token Exchange for service accounts (introduced in `1.9.0`) and short-format service account tokens (`<= 128` characters), alongside `kanidm-unixd` bind-mount home mapping and TPM-protected offline UNIX/SSH authentication ([Kanidm `RELEASE_NOTES.md`](https://github.com/kanidm/kanidm/blob/master/RELEASE_NOTES.md)).
- **Operational reliability & security**: Fixed LDAP bind state reset on authentication failure (`#4569`), addressed a High-severity SCIM filter parsing stack-exhaustion DoS advisory, and supports 2-node HA database replication, Passkeys/WebAuthn (including attested passkeys), RADIUS, and read-only LDAPS ([Kanidm `RELEASE_NOTES.md`](https://github.com/kanidm/kanidm/blob/master/RELEASE_NOTES.md), [`kanidm_client` on lib.rs](https://lib.rs/crates/kanidm_client)).

### 2.2 SPIFFE/SPIRE for Workload Identity

Where Kanidm authenticates humans and SSH hosts, **SPIFFE/SPIRE** issues cryptographically attested, short-lived **X.509 SVIDs** (for mTLS) and **JWT-SVIDs** to workloads running on Talos Linux / Kubernetes and `fleet` nodes. Workloads receive identity via the local Workload API Unix domain socket based on node and pod/process attestation—eliminating static OAuth2 client secrets and manual TLS certificate rotation for east-west RPCs. See [SPIFFE/SPIRE Workload Identity on K8s & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md) for node/workload attestation details.

### 2.3 SpiceDB / OpenFGA for Fine-Grained ReBAC

Putting per-document, per-repo, or per-room ACLs into Kanidm OIDC group claims quickly hits JWT header size limits (`4–8 KB` at ingress proxies) and creates stale-permission windows until token expiry. Delegating object-level authorization to a Zanzibar-inspired ReBAC engine—**SpiceDB** or **OpenFGA**—keeps Kanidm's directory strictly focused on coarse identity, MFA/Passkey assurance, and coarse org/admin roles:

- **SpiceDB consistency model**: Implements Google Zanzibar's Zookie pattern via **ZedTokens** returned on `WriteRelationships`, `DeleteRelationships`, `CheckPermission`, and `BulkCheckPermission`. Passing `at_least_as_fresh: ZedToken` protects against the **New Enemy Problem** (stale-cache authorization after a permission revocation + sensitive content update) while preserving in-memory and datastore cache hit rates ([AuthZed Consistency Docs](https://authzed.com/docs/spicedb/concepts/consistency)).
- **SpiceDB operational practices**: AuthZed recommends gRPC over HTTP for production calls, treating schema updates like database migrations tested via `zed validate` + `spicedb serve-testing`, reserving connection pools (`pgxpool_empty_acquire` monitoring on Postgres/CockroachDB), and using globally unique external object identifiers ([AuthZed Best Practices](https://authzed.com/docs/spicedb/best-practices)).
- **OpenFGA interoperability & migration**: OpenFGA (CNCF Incubating) uses `schema 1.1` `.fga` models and `.fga.yaml` assertion suites; AuthZed maintains an official migration skill (`openfga-to-spicedb`) highlighting subtle semantic traps such as reversed arrow operand order (`member from parent` → `parent->member`) and requiring differential shadow testing against `.fga.yaml` assertions ([AuthZed `openfga-to-spicedb`](https://github.com/authzed/authzed-marketplace/blob/main/spicedb-dev/skills/openfga-to-spicedb/SKILL.md)).

## 3. Plane Boundary & Trust Handoff Matrix

| Dimension                | Plane 1: Kanidm `1.12.x`                             | Plane 2: SPIFFE/SPIRE                                 | Plane 3: SpiceDB / OpenFGA                                 |
| ------------------------ | ---------------------------------------------------- | ----------------------------------------------------- | ---------------------------------------------------------- |
| **Primary Principals**   | Humans, SSH hosts, external OAuth2/CLI clients       | Services, containers, `fleet` workers, CI runners     | Subject IDs (`user:<uuid>`, `workload:<spiffe_id>`)        |
| **Credential Format**    | WebAuthn/Passkeys, OIDC JWT (AES-256-GCM), TPM PAM   | Short-lived X.509 SVIDs (mTLS), JWT-SVIDs             | Relationship tuples + causal `ZedToken`                    |
| **Source of Truth For**  | Who the user/host is, MFA level, coarse admin groups | Which binary/pod is calling which service             | Whether principal `S` can perform action `A` on object `O` |
| **Must NOT Store**       | Per-document/repo ACLs, high-churn tenant roles      | Human passwords, business-level object permissions    | Human credentials, MFA factors, session cookies            |
| **Failure Blast Radius** | New logins/SSH pause (TPM offline cache helps hosts) | New SVID renewals pause; existing SVIDs run until TTL | Protected APIs fail closed on AuthZ check timeout          |

### Recommended Request Flow

1. **Ingress (Human → Gateway)**: User authenticates via Kanidm `1.12.x` Passkey/OIDC; gateway validates OIDC JWT signature via Kanidm JWKS and extracts immutable `sub` UUID (never mutable username/email).
2. **East-West (Gateway → Service)**: Gateway calls downstream `fleet`/`id` gRPC service over SPIFFE mTLS; downstream authenticates the caller's `spiffe://` SAN from the X.509 SVID and trusts the forwarded verified `sub` claim only from authorized gateway SPIFFE IDs.
3. **Object AuthZ (Service → SpiceDB/OpenFGA)**: Service queries `CheckPermission(resource, permission, subject=user:<sub_uuid>)` with the resource's stored `ZedToken` (`at_least_as_fresh`) before reading or mutating state.
4. **Token Exchange (CLI/Bot → API)**: Non-interactive CLI tools use Kanidm RFC 8693 Token Exchange or short-format service account tokens rather than embedding long-lived user credentials.

## 4. Trade-Offs, Failure Modes & Performance Considerations

- **Immutable subject keys**: Never key SpiceDB/OpenFGA tuples on email addresses or POSIX usernames from Kanidm; always use Kanidm's immutable UUID (`sub`) so username renames never orphan or hijack permissions.
- **ZedToken storage overhead**: Storing a `ZedToken` column alongside each protected resource in Postgres/SQLite adds a tiny metadata write on every ACL/content mutation, but completely eliminates the need for expensive `fully_consistent: true` reads on hot paths ([AuthZed Consistency Docs](https://authzed.com/docs/spicedb/concepts/consistency)). For low-sensitivity reads, configuring `--datastore-revision-quantization-interval` trades a bounded staleness window for higher cache hit rates.
- **Homelab operational footprint**: Running Kanidm + SPIRE Server/Agent + SpiceDB + Postgres on a small homelab cluster adds 4 stateful/control-plane moving parts. On a single-node homelab, start with Kanidm `1.12` + Postgres-backed SpiceDB (or OpenFGA) and add SPIRE once multi-node Talos/Kubernetes workloads require automated east-west mTLS.
- **Cross-platform / Wasm / Android implications**:
  - **Browser / Wasm (`id`, `Super`, `Launchpad`)**: Use OIDC Authorization Code + PKCE against Kanidm `1.12` (note `#4516` enforces consent on localhost redirects during local dev); never expose SpiceDB gRPC directly to browsers—always mediate through the API gateway.
  - **Android**: Native Passkeys/Credential Manager pair cleanly with Kanidm's WebAuthn support and PKCE loopback/custom-scheme redirects, keeping zero static tokens on device.

## 5. Evidence Classification

- **Verified Facts**:
  - Kanidm `1.12.0` (`2026-11-01`, patched through `1.12.4` on `2026-12-15`) upgraded OAuth2 encryption to AES-256-GCM, added account signup (`#4625`), documented OAuth2 key rotation (`#4588`), enforced consent on localhost redirects (`#4516`), fixed LDAP bind state reset (`#4569`), and fixed a High-severity SCIM filter parsing stack-exhaustion DoS ([Kanidm `RELEASE_NOTES.md`](https://github.com/kanidm/kanidm/blob/master/RELEASE_NOTES.md), [`kanidm_client` on lib.rs](https://lib.rs/crates/kanidm_client)).
  - SpiceDB returns `ZedToken`s on `CheckPermission`, `BulkCheckPermission`, `WriteRelationships`, and `DeleteRelationships` to prevent the New Enemy Problem via `at_least_as_fresh` consistency ([AuthZed Consistency Docs](https://authzed.com/docs/spicedb/concepts/consistency)).
  - AuthZed recommends gRPC clients over HTTP for production SpiceDB, schema validation via `zed validate`, and monitoring `pgxpool_empty_acquire` on Postgres/CockroachDB datastores ([AuthZed Best Practices](https://authzed.com/docs/spicedb/best-practices)).
- **Vendor / Upstream Claims**:
  - AuthZed's migration tooling (`openfga-to-spicedb`) states that schema compilation alone is insufficient to prove semantic equivalence and requires differential verification against `.fga.yaml` test assertions ([AuthZed `openfga-to-spicedb`](https://github.com/authzed/authzed-marketplace/blob/main/spicedb-dev/skills/openfga-to-spicedb/SKILL.md)).
- **Speculation / Open Engineering Questions**:
  - Exact p99 latency of SpiceDB vs. OpenFGA on the Threadripper homelab Postgres instance under `fleet` burst workloads has not yet been benchmarked locally.
  - Whether `id` peer-to-peer offline sessions should mint short-lived delegated capability tokens (e.g., UCAN/Meadowcap) bridged from Kanidm OIDC claims remains an open design track.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Fleet` & Homelab**: Establishes the canonical three-plane boundary across Talos/Kubernetes and bare-metal nodes: Kanidm `1.12` for human SSO and TPM-backed SSH (`kanidm-unixd`), SPIRE for service-to-service mTLS, and SpiceDB/OpenFGA for tenant/project ACLs.
- **`id`**: Uses Kanidm `sub` UUIDs as the root human identity anchor while delegating fine-grained document, workspace, and collaboration permissions to ReBAC (or capability attenuation for offline-first sync).
- **`Launchpad` & `Super`**: Keeps browser/edge auth stateless (Kanidm OIDC PKCE) while allowing server-side APIs to enforce per-project, per-deployment, and per-room permissions without bloating JWT cookies.
- **`Roc`**: Service/worker plugins written in Roc receive already-verified principal IDs and capability grants from the host gateway rather than re-implementing OIDC/mTLS crypto inside Roc code.

## 7. Primary Citations & Cross-Links

- [Kanidm Releases — GitHub](https://github.com/kanidm/kanidm/releases)
- [Kanidm `RELEASE_NOTES.md` — GitHub](https://github.com/kanidm/kanidm/blob/master/RELEASE_NOTES.md)
- [`kanidm_client` Crate Overview — lib.rs](https://lib.rs/crates/kanidm_client)
- [SpiceDB Consistency & ZedTokens — AuthZed Docs](https://authzed.com/docs/spicedb/concepts/consistency)
- [SpiceDB Best Practices — AuthZed Docs](https://authzed.com/docs/spicedb/best-practices)
- [OpenFGA to SpiceDB Migration Guide — AuthZed GitHub](https://github.com/authzed/authzed-marketplace/blob/main/spicedb-dev/skills/openfga-to-spicedb/SKILL.md)
- Companion catalog entries:
  - [Kanidm (`1.5.0`–`1.12.0`, 2025–2026)](./kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md)
  - [OpenFGA & SpiceDB Comparison](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md)
  - [SPIFFE/SPIRE Workload Identity on K8s & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md)
