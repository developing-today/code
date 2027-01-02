# Harbor v2.15–v2.16 and Zot v2.1.24 (2025–2026): Self-Hosted OCI Registries, CEL AuthZ, Cosign v3 Referrers, S3/R2 Backends, and Spegel P2P Mirroring for Fleet, Talos, and Homelab

- **Category:** Databases, AuthZ & Infra (OCI Artifact Registries, Supply-Chain Security, Kubernetes Infrastructure)
- **Last Verified:** 2027-01-02
- **Primary Upstream Releases & References:**
  - `goharbor/harbor` `v2.15.2`–`v2.16.0` (Jul–Nov 2026) — [Harbor GitHub Releases](https://github.com/goharbor/harbor/releases), [Harbor Release Plans](https://github.com/goharbor/harbor/wiki/Release-plans), [Harbor v2.15.6 Release Notes](https://container-registry.com/docs/release-notes/harbor/v2.15.6/), [SUSE Private Registry Harbor 2.15.x Changelog (2026-12-10)](https://documentation.suse.com/cloudnative/suse-private-registry/single-html/private-registry/)
  - `project-zot/zot` `v2.1.14`–`v2.1.24` (Dec 6, 2026) — [Zot GitHub Releases](https://github.com/project-zot/zot/releases), [Zot What's New (`v2.1.24`)](https://zotregistry.dev/v2.1.24/general/whats-new/), [Zot Architecture](https://zotregistry.dev/v2.1.14/general/architecture/), [Zot Verifying Image Signatures (`v2.1.22`)](https://zotregistry.dev/v2.1.22/articles/verifying-signatures/), [Zot Released Images (`v2.1.24`)](https://zotregistry.dev/v2.1.24/general/releases/)
  - `spegel-org/spegel` (Stateless Cluster-Local OCI Mirror) — [Spegel GitHub Repository](https://github.com/spegel-org/spegel), [Spegel Kubernetes Deployment Notes (2026-02-24)](https://blog.devops.dev/reduce-drastically-the-time-to-pull-images-on-kubernetes-with-spegel-85c2537decd1)
  - Field Comparison & Air-Gapped Topology — [Stribog: Harbor and Zot for Air-Gapped Images (2026-07-30)](https://stribog.com/blog/harbor-zot-self-hosted-container-registry-supply-chain-replication), [OpenTechHub Zot Assessment (2026-12-26)](https://www.opentechhub.io/zot/)

## Executive Summary

Self-hosted OCI container and artifact registries split cleanly in 2026 into two architectural tiers that speak the exact same **OCI Distribution Specification**:

1. **Zot (`v2.1.24`, December 6, 2026 — CNCF Sandbox, Apache-2.0):** A single statically compiled Go binary (`zot` full build or `zot-minimal` core-only build) that stores artifacts natively in **OCI Image Layout** on a local filesystem or S3/R2/GCS/Azure object storage with **zero external database required** on single-node deployments (local BoltDB `meta.db`, scaling out via Redis or DynamoDB MetaDB). Across `v2.1.14`–`v2.1.24`, Zot added **CEL conditional authorization** (`v2.1.17`), **Workload Identity Federation** (`v2.1.14`, `v2.1.19`), **Cosign v3 Sigstore bundles** via OCI referrers (`v2.1.22`), **Trivy SBOM artifact generation** (`v2.1.18`), **signed-URL blob redirects** (`storage.redirectBlobURL`), and **on-demand streaming sync** (`#4407`).
2. **Harbor (`v2.15.2`–`v2.16.0`, July–October 2026 — CNCF Graduated, Apache-2.0):** A multi-component enterprise registry wrapping CNCF Distribution (`registry:3.1.4`) with PostgreSQL (`harbor-db`), Redis/Valkey, Core, Jobservice, Trivy adapter, and a mature multi-tenant web UI. Harbor `v2.15.x`–`v2.16.0` hardened blob-mount project validation, enforced `iat` JWT claims, eliminated `report_vulnerability_record` PostgreSQL bloat on unchanged re-scans (`v2.15.6`), and shipped custom project roles, a rewritten proxy cache, registry referrer support, and dedicated event-triggered replication policies (`v2.16.0`).

For `developing-today/code` (`fleet`, `launchpad`, and the Threadripper Talos homelab), **Zot** backed by **Cloudflare R2** (or self-hosted Garage/S3) is the highest-leverage default for lean self-hosted OCI storage, Nix OCI images, and Helm/Wasm artifacts, optionally paired with **Spegel** as a stateless P2P node-local pull mirror inside Talos clusters. **Harbor** becomes warranted only when multi-tenant project quotas, rich audit/UI workflows, or mature enterprise governance justify operating PostgreSQL + Redis + Jobservice alongside the registry.

## 1. Zot (`v2.1.14`–`v2.1.24`, December 2026)

### Architecture & Storage Model

- **OCI-First Single Binary:** Zot strictly implements the OCI Distribution Specification for HTTP APIs and stores blobs/manifests directly in **OCI Image Layout** (no proprietary storage schema; data exit is a direct directory or bucket copy). Conditional builds separate `zot-minimal` (core dist-spec only) from full `zot` (`sync`, `search` with Trivy CVE scanning, `imagetrust`/`trust`, `ui`, `mgmt`, `scrub`, `lint`, `metrics`, `profile`, `userprefs`, `events`), plus `zxp` (standalone exporter for `zot-minimal`) and `zb` (benchmark tool).
- **Zero-DB Single Node vs. Scale-Out MetaDB:** When the `search` extension is enabled, Zot maintains a GraphQL-queryable metadata database (`meta.db` via local **BoltDB** by default, or **Redis** / **DynamoDB** for multi-node scale-out clusters introduced in `v2.1.0`). Local filesystem deployments support hard-link deduplication and `sendfile` zero-copy local blob GETs (`#4715`).
- **Cloud & S3-Compatible Object Storage (`v2.1.15`–`v2.1.24`):** Supports AWS S3 / S3-compatible backends (including Cloudflare R2 and self-hosted Garage), **GCS** (`v2.1.15`), and **Azure Blob Storage** (`v2.1.18`), plus `storage.fastRestart` (skipping redundant startup storage walks when safe) and `storage.redirectBlobURL` (redirecting client blob pulls directly to backend signed URLs to avoid proxying large layer bytes through the registry pod).

### AuthZ, Supply-Chain Trust & 2026 Hardening

- **Conditional Authorization via CEL (`v2.1.17`):** Supports Common Expression Language (CEL) policies for fine-grained access control—including locking/freezing selected image tags (`#4717`)—alongside per-user repository namespaces (`#4502`), OIDC + API key bearer auth (`#4243`), **Workload Identity Federation** (`v2.1.14`, `v2.1.19`), mTLS (`v2.1.12`), and FIPS 140-3 builds (`v2.1.9`, `v2.1.11`).
- **Cosign v3 & Notation Verification (`v2.1.22`):** Verifies Cosign (including **Cosign v3 Sigstore bundles**, `bundle.v0.3+json`, discovered via the OCI referrers API) and Notation signatures against uploaded public keys/certificates. Since `v2.1.22`, verification reads signature payloads directly from blob storage rather than bloating MetaDB (note: attestations alone do not mark an image as signed).
- **Built-in Trivy Scanning & SBOMs (`v2.1.18`):** Embeds Trivy CVE database polling and Trivy-based SBOM artifact generation without deploying a separate scanner microservice.
- **Sync & Air-Gap Reliability (`v2.1.21`–`v2.1.24`):** Streams image blobs to clients during on-demand sync (`#4407`), supports sparse multi-arch indexes with periodic platform filters (`#4410`), maps transient storage failures to HTTP `503` instead of misleading client `404`s (`#4512`), restricts blob `HEAD`/range reads to repo-local scope by default (`#4363`), fixes scale-out GC to collect only member-owned repos (`#4713`), recovers incomplete repo metadata on startup (`#4776`), and adds eMudhra CA distrust (`v2.1.23`).

### Failure Modes & Operational Gotchas

- **BoltDB File Size Growth:** Local `meta.db` (BoltDB) does not automatically shrink on disk after large deletions/metadata churn; reclaiming space requires stopping Zot and recreating `meta.db` from storage (Redis/DynamoDB backends are unaffected).
- **Hard-Link Deduplication Constraint:** Content deduplication on local filesystems requires a filesystem with hard-link support.
- **CNCF Sandbox Maturity:** Smaller ecosystem and community footprint than CNCF Graduated Harbor, with fewer third-party UI/governance integrations.

## 2. Harbor (`v2.15.2`–`v2.16.0`, July–December 2026)

### Architecture & 2026 Release Evolution

Harbor layers enterprise multi-tenancy, RBAC, audit logging, replication, proxy caching, and vulnerability policy gates on top of CNCF Distribution (`registry:3.1.4`), **PostgreSQL**, **Redis/Valkey**, Core, Jobservice, and pluggable scanners (Trivy).

- **Harbor `v2.15.2` (July 2026) & `v2.15.5` (Late 2026) Security Hardening:**
  - Validated blob-mount source projects and rejected JWT tokens missing the `iat` claim (`v2.15.2`).
  - Disabled and ignored `tlog` during Cosign signing checks and verification (`v2.15.2`).
  - Limited audit and manifest request bodies with enforced byte limits during decompression, and redacted pagination links and upload locations from rejection errors (`v2.15.5`).
  - Fixed IPv6 zone-identifier exact comparison in same-origin checks (`v2.15.5`).
- **Harbor `v2.15.6` (August 2026) Database Bloat Fix:**
  - Eliminated unbounded growth of PostgreSQL `report_vulnerability_record` when re-scanning unchanged artifacts. Existing clusters with bloated tables still require a one-time `VACUUM (FULL)` or `pg_repack` plus `REINDEX`.
  - Stabilized vulnerability `report_id` across re-scans (integrations relying on `report_id` as a per-scan identifier must migrate to scan execution or task IDs).
- **Harbor `v2.16.0` (FC Sep 30, RC Oct 16, GA Oct 30, 2026):**
  - Added **custom project roles** beyond built-in Admin/Maintainer/Developer/Guest roles.
  - Replaced legacy pull-through cache with a rewritten **proxy cache** supporting repository filters, registry referrer support, and retention settings at project creation time.
  - Separated event-triggered replication into dedicated policies and added aggregated task execution error reporting.

### Commercial vs. Upstream OSS Boundary (Verified Distinction)

Upstream CNCF Harbor is Apache-2.0, but commercial downstream distributions (such as `container-registry.com` / SUSE Private Registry) bundle proprietary enterprise add-ons—including **Workload Identity Federation**, **SFTP storage adapter**, **AWS RDS IAM authn**, **PGX DB OpenTelemetry metrics**, and **Multi-Format Artifact Repositories**. Verify whether a needed feature exists in upstream `goharbor/harbor` before assuming OSS parity (for example, upstream Zot includes Apache-2.0 Workload Identity Federation out of the box, whereas Harbor's WIF in `v2.15.6` notes is listed under commercial enhancements).

## 3. Spegel: Stateless Cluster-Local P2P OCI Mirroring

**Spegel** (`spegel-org/spegel`) complements either Zot or Harbor inside Kubernetes clusters by running a stateless DaemonSet that forms a P2P OCI registry mirror across node `containerd` caches—eliminating redundant external egress, shielding workloads from upstream registry outages/rate limits, and accelerating pod image pulls without persistent volumes.

- **Hard Operational Constraints:**
  - Requires at least **3 nodes** (odd count recommended) for P2P bootstrap/leader election; smaller clusters fail with `routing table is empty after bootstrapping`.
  - Requires writable `containerd` CRI configuration (`config_path = "/etc/containerd/certs.d"` and `discard_unpacked_layers = false`). This works cleanly on **Talos Linux** (via machine config patches) and self-managed bare-metal K8s, but is unsupported on locked managed Kubernetes control planes/node pools (GKE, DigitalOcean) where `containerd` config cannot be customized.
  - Project explicitly positions itself with an evolving API and best-effort community support geared toward homelabs and individual contributors.

## 4. Comparative Decision Matrix

| Dimension                    | Zot `v2.1.24` (CNCF Sandbox)                                          | Harbor `v2.16.0` (CNCF Graduated)                                                   | Spegel (Cluster Mirror)                                |
| ---------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------ |
| **Runtime Footprint**        | Single static Go binary (`zot` or `zot-minimal`)                      | Multi-service stack (Distribution + PostgreSQL + Redis + Core + Jobservice + Trivy) | Stateless DaemonSet per K8s node                       |
| **Storage Layout**           | Strict OCI Image Layout (local FS, S3/R2, GCS, Azure)                 | CNCF Distribution backend + PostgreSQL metadata                                     | Ephemeral node `containerd` content store              |
| **AuthZ & Identity**         | Native RBAC + **CEL policies** (`v2.1.17`), OIDC, WIF (Apache-2.0)    | Multi-tenant projects, custom project roles (`v2.16`), OIDC/LDAP, Robot Accounts    | None (cluster-internal pull-through cache)             |
| **Supply-Chain & Scanning**  | Built-in Trivy CVE + SBOM (`v2.1.18`), Cosign v3 + Notation referrers | Pluggable Trivy adapter, Cosign/Notation, policy gates, audit logs                  | Preserves upstream digests; no independent scanning    |
| **Blob Egress Optimization** | `storage.redirectBlobURL` signed-URL redirects + `sendfile`           | Proxy cache (`v2.16` rewrite) + Dragonfly/Kraken P2P integration                    | Cluster-local P2P layer sharing                        |
| **Best Fit**                 | Homelab, edge sites, lean `fleet` clusters, R2-backed OCI store       | Large multi-tenant orgs needing UI, audit, and project quotas                       | Accelerating pulls inside 3+ node Talos/bare-metal K8s |

## 5. Actionable Relevance to `developing-today/code` (`fleet`, `launchpad`, Talos Homelab)

1. **Default Self-Hosted OCI Registry for `fleet` & Threadripper Homelab — Zot + Cloudflare R2 (or Garage):** Deploy a single `ghcr.io/project-zot/zot:v2.1.24` instance backed by Cloudflare R2 (leveraging zero-egress bandwidth and `storage.redirectBlobURL` so Talos nodes pull layers directly via signed URLs) or local Garage S3. Use Zot's native **CEL authorization policies** to freeze immutable release tags and enforce Cosign v3 / Notation verification before promotion, while keeping PostgreSQL and Redis out of the registry failure domain.
2. **Air-Gap / Split-Site Pattern (Harbor Central + Zot Edge):** Because both Zot and Harbor strictly speak OCI Distribution Spec, `fleet` can start with Zot everywhere and—only if multi-tenant org governance later demands Harbor—replicate from a central Harbor instance out to edge Zot nodes via Zot's on-demand streaming sync (`#4407`) and sparse multi-arch platform filtering (`#4410`).
3. **Talos Linux + Spegel Fast-Pull Layer:** On 3+ node Talos clusters, enable `containerd` `discard_unpacked_layers = false` and `certs.d` mirror configuration to layer Spegel in front of Zot/GHCR/Docker Hub, cutting cold-start pull latency and protecting against upstream rate limits—while keeping Spegel out of 1–2 node dev clusters where P2P bootstrap fails.
4. **OIDC & Policy Alignment:** Pair Zot's OIDC + CEL authz with `zitadel` / `pocket-id` (already evaluated in the catalog) and **Kyverno CEL** admission policies so cluster-side image signature checks and registry-side tag-freeze rules share one consistent CEL policy language.

## 6. Related Catalog Entries

- [BuildKit 0.35.0 to 0.35.2 (Dec 2026): Nine-CVE Floor, Git-Tag Cache Poisoning, Remote Builders & vs. Nix R2 Cache](./buildkit-0350-to-0352-dec-2026-nine-cve-floor-git-tag-cache-poisoning-state-dir-escape-remote-builders-and-vs-nix-r2-cache-for-fleet-and-launchpad-2026.md)
- [Cloudflare R2 (2025–2027): Pricing Shift, 100 Gbps Bandwidth, Local Uploads & Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
- [Garage v2.6 vs. RustFS, VersityGW & Cloudflare R2 for Homelab and Fleet Object Storage (2026)](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)
- [Kyverno 1.14 to 1.20 CEL Policies & External Secrets Operator 1.0 to 2.0 on Talos Kubernetes](./kyverno-114-to-120-cel-policies-and-external-secrets-operator-10-to-20-with-openbao-gcp-secret-manager-and-cve-2026-130877-on-talos-kubernetes-for-fleet-and-launchpad-2026.md)
- [Talos 1.16 Alpha & Omni 1.15.2 (Dec 2026): GHSA-f8w3 Image Pull Policy, UKI Disk GUIDs & KVM Isolation](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)
- [Zitadel v3 to v4.22 & Pocket ID v3 (Passkey OIDC/SCIM/MCP) vs. Keycloak, Kanidm & Ory](./zitadel-v3-to-v422-agpl3-postgres-only-login-v2-and-pocket-id-v3-passkey-oidc-scim-mcp-vs-keycloak-268-kanidm-112-and-ory-for-id-fleet-and-homelab-2026.md)
