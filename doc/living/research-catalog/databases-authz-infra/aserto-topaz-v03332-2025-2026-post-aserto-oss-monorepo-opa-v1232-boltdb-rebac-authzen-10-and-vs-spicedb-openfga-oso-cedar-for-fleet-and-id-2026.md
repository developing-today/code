# Aserto Topaz `v0.33.32` (2025–2026): Post-Aserto Open-Source Monorepo, Embedded OPA `v1.23.2` + BoltDB ReBAC Directory, OpenID AuthZEN `1.0`, and Comparison vs. SpiceDB, OpenFGA, Oso, and Cedar for `Fleet` and `id` (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b220`)
- **Last verified**: 2026-12-31
- **Tracking**: `Refs #20785`
- **Primary targets**: `Fleet`, `id`, `Super`, `Launchpad`, Cloudflare Workers/R2, Talos/Kubernetes Homelab
- **Related catalog notes**:
  - [Zanzibar ReBAC Late-2026 Field Comparison: SpiceDB `v1.57.1`, OpenFGA `v1.22.1`, Permify `v1.7.6`, Ory Keto `v26.2.0`, SpiceDB Postgres FDW, and `CVE-2026-40091` for `Fleet` and `id` (2026)](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
  - [SpiceDB `1.57.2` and `1.58.0` (Dec 2026): `GHSA-4342` Cache Collision, Signal Query Planner, Batched Lookup, and PG/CRDB Hardening](./spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md)
  - [SpiceDB `1.56.2` Security, Embedded Mode, Materialize GA, and Spanner/CRDB Fixes (2026)](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)
  - [OpenFGA v2 Weighted-Graph Check vs. SpiceDB Distributed Query Planner (2026)](./openfga-v2-weighted-graph-check-vs-spicedb-distributed-query-planner-2026.md)
  - [OpenID AuthZEN `1.0` Final (2026): PEP-PDP Wire API, Discovery, Batch/Search, OpenFGA, Cerbos, Keycloak `26.8`, SpiceDB Gaps, and Agentic IAM](./openid-authzen-10-final-2026-pep-pdp-wire-api-discovery-batch-search-openfga-cerbos-keycloak-268-spicedb-gaps-and-agentic-iam-for-fleet-and-id-2026.md)
  - [OpenID AuthZEN `1.0` Final (Jan 2026): CoAZ, MCP Obligations, and RFC 8693 / SPIFFE PEP-PDP Architecture on Talos](./openid-authzen-10-final-jan-2026-coaz-mcp-obligations-and-rfc8693-spiffe-pep-pdp-architecture-with-envoy-gateway-spicedb-openfga-and-cerbos-on-talos-2026.md)
  - [Oso Cloud and Polar (Oct 2026): Tiny Acquisition, Temporal Team Move, Cell SQLite/Kafka Local SQL Filtering, and vs. SpiceDB/OpenFGA/Cedar/Cerbos](./oso-cloud-and-polar-oct-2026-tiny-acquisition-temporal-team-move-cell-sqlite-kafka-local-sql-filtering-and-vs-spicedb-openfga-cedar-cerbos-for-fleet-and-id-2026.md)
  - [Cedar `v4.12` and Cedarling Wasm/Android Agent Guardrails for `id` and `Launchpad` (Starter)](./starter-cedar-v412-and-cedarling-wasm-android-agent-guardrails-for-id-and-launchpad-2026.md)
  - [ZITADEL `v3`–`v4.22` and Pocket ID `v3` vs. Keycloak `26.8`, Kanidm `1.12`, and Ory for `id`, `Fleet`, and Homelab (2026)](./zitadel-v3-to-v422-agpl3-postgres-only-login-v2-and-pocket-id-v3-passkey-oidc-scim-mcp-vs-keycloak-268-kanidm-112-and-ory-for-id-fleet-and-homelab-2026.md)
  - [Talos `1.16` Alpha and Omni `1.15.2` (Dec 2026): `GHSA-f8w3`, UKI Disk GUIDs, KVM Isolation, and FIPS Revert](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)

## Executive Summary

**Topaz** (`aserto-dev/topaz`, Apache-2.0) is an open-source, single-process authorization engine that combines an **embedded Open Policy Agent (OPA / Rego)** evaluator with a **Zanzibar-inspired ReBAC directory** stored locally in **BoltDB (`bbolt`)**, exposing gRPC, REST, and **OpenID AuthZEN `1.0`** APIs ([Topaz Architecture](https://www.topaz.sh/docs/architecture); [GitHub — `aserto-dev/topaz`](https://github.com/aserto-dev/topaz)).

Two late-2025/2026 developments fundamentally changed how Topaz should be evaluated for `developing-today/code`:

1. **Commercial wind-down, active open-source survival (Verified)**: Aserto announced on April 27, 2025 that it was winding down its commercial SaaS control plane and ceased commercial operations on **May 31, 2025** ([The final chapter for Aserto](https://www.aserto.com/blog/the-final-chapter-for-aserto); [Aserto Blog](https://www.aserto.com/blog); [Start with Identity, Dec 26, 2026](https://startwithidentity.com/vendors/authorization/aserto/)). Despite the company closing, Topaz maintainers continued shipping regularly throughout 2025–2026, culminating in **`v0.33.32` (Dec 19, 2026)** with OPA `v1.23.2`, Go `1.27.5`, OpenID AuthZEN `access` service `v1.0.3`, batch/import/export improvements, and a **Nov 27, 2026 monorepo consolidation (`#791`)** that pulled all `aserto-dev` Go dependencies into `aserto-dev/topaz` ([`aserto-dev/topaz` Releases](https://github.com/aserto-dev/topaz/releases)).
2. **Sharp architectural trade-off for `Fleet` and `id` (Verified)**: Topaz is uniquely strong when a team wants **RBAC + ABAC (Rego) + ReBAC (graph tuples) + AuthZEN `1.0`** in a single zero-external-DB sidecar with OCI-packaged policies. However, with no hosted control plane, a **single-writer BoltDB store**, pre-1.0 status (`v0.33.x`), and a small maintainer base (~20 contributors, ~1,400 GitHub stars; [FAUN 2026](https://faun.dev/toolbox/aserto-vs-topaz/)), Topaz is **not** a drop-in replacement for horizontally sharded SpiceDB/OpenFGA in multi-tenant `Fleet` clusters, nor is its Go daemon embeddable inside Android/Wasm `id` clients where Rust-based Cedar/Cedarling fits better.

## 1. History, Governance & 2025–2026 Release Trajectory

- **Origins (2020–2024)**: Built by Aserto (Omri Gazitt and Gert Drapers) as the open-source edge authorizer behind Aserto's hosted control plane, open-sourced under **Apache-2.0** in 2022 ([Start with Identity](https://startwithidentity.com/vendors/authorization/aserto/); [FAUN 2026](https://faun.dev/toolbox/aserto-vs-topaz/)). Aserto also co-proposed the **OpenID AuthZEN Working Group** in October 2023 and co-authored the AuthZEN PEP-PDP interoperability scenarios ([Aserto AuthZEN](https://www.aserto.com/lp/authzen)).
- **Commercial Shutdown (Apr–May 2025)**: On April 27, 2025, Aserto announced the shutdown of its commercial SaaS control plane effective **May 31, 2025**, committing to keep Topaz alive as an independent open-source project ([The final chapter for Aserto](https://www.aserto.com/blog/the-final-chapter-for-aserto)).
- **2026 Engineering Milestones (`v0.33.x`, Verified from GitHub Releases)**:
  - **Feb 2026 (`#668`)**: Added v4 directory schema plumbing into the `v0.33` line.
  - **Oct–Nov 2026 (`v0.33.25`–`#786`)**: Upgraded `azm@v0.2.26` (`#770`), OPA to `v1.22.0` (`#778`), **OpenID AuthZEN `access` service to `v1.0.3`** (`#781`), `go-yaml@v4.0.0` (`#783`), and Go `1.27.4` (`#786`).
  - **Nov 27, 2026 (`#791`, `#792`, `#793`)**: Consolidated all `aserto-dev` Go dependencies directly into the `aserto-dev/topaz` monorepo (`#791`), added `migrate` definitions to `proto/directory` (`#792`), and split out `topaz-opa` (`#793`). For self-hosters, `#791` materially reduces upstream dependency rot risk.
  - **Dec 10–19, 2026 (`v0.33.32`)**: Upgraded OPA to **`v1.23.2`** (`#804`) and Go to **`1.27.5`** (`#801`), and shipped `feat/writer.import` (`#803`), `feat/reader.export` (`#805`), and `feat/batch` (`#806`) with GPG-signed multi-arch release binaries (`topaz`, `topaz-db`, `topaz-backup`) and **SPDX SBOMs** (`*.spdx.sbom.json`) ([`aserto-dev/topaz` Releases](https://github.com/aserto-dev/topaz/releases)).

## 2. Architecture: Embedded OPA + BoltDB ReBAC Directory + OCI Supply Chain

Topaz packages five cooperating subsystems into a single Go binary/container (`topazd` / `topaz`, accompanied by `topaz-db`, `topaz-opa`, and `topaz-backup`; [GitHub — `aserto-dev/topaz`](https://github.com/aserto-dev/topaz); [Topaz Architecture](https://www.topaz.sh/docs/architecture)):

1. **Embedded OPA Policy Engine (`v1.23.2`)**: Evaluates declarative **Rego** policies + JSON data files against three request contexts (`Identity`, `Policy`, `Resource`) via `authz/is`, `authz/query`, and `authz/decisiontree` ([Topaz Authorization](https://www.topaz.sh/docs/authorizer-guide/authz); [Topaz Policies](https://www.topaz.sh/docs/policies)).
2. **Embedded Zanzibar-Inspired Directory (`edge-ds` on BoltDB / `bbolt`)**: Stores typed objects (each carrying an extensible JSON property bag), relations, and computed permissions defined in a YAML **Manifest v3** (`aserto.directory.model.v3`, JSON Schema at `https://www.topaz.sh/schema/manifest.json`) ([Model APIs](https://www.topaz.sh/docs/directory/model); [Manifest CLI](https://www.topaz.sh/docs/command-line-interface/topaz-cli/manifest); [`topaz-backup` boltdb plugin](https://pkg.go.dev/github.com/aserto-dev/topaz/topaz-backup/internal/plugins/boltdb)).
3. **OPA Directory Built-ins**: Rego rules query the local directory in-process via `ds.object`, `ds.check`, `ds.checks`, and `ds.graph` (which supports `explain: true` to return connecting graph paths), allowing a single policy decision to fuse ABAC (`input.user.properties.department == "IT"`), time-of-day rules, and Zanzibar-style ReBAC checks (`ds.check(...)`) without a network hop ([Built-in Functions](https://www.topaz.sh/docs/directory/built-ins); [Topaz Policies](https://www.topaz.sh/docs/policies)). Legacy `ds.identity` and `ds.user` built-ins are deprecated in favor of manifest-driven object lookups.
4. **Immutable OCI Policy Bundles**: Policies compile into signed OCI artifacts pulled from standard registries (`ghcr.io` or private OCI registries) via OPA's OCI bundle loader (`type: "oci"`), enabling GitOps/supply-chain signing without a proprietary policy server ([Topaz Home](https://www.topaz.sh/); [Decision Logs](https://www.topaz.sh/docs/decision-logs)).
5. **Decision Logging & Edge/Remote Topologies**: Implemented as the `aserto_decision_log` OPA plugin writing rotating JSON files or shipping to a remote collector ([Decision Logs](https://www.topaz.sh/docs/decision-logs)). In Kubernetes ([`aserto/topaz` Helm chart](https://artifacthub.io/packages/helm/topaz/topaz)), Topaz can run with (a) a standalone local BoltDB directory, (b) a local BoltDB directory periodically polling a central directory via `directory.edge.sync` (`intervalMinutes: 1` default), or (c) direct RPCs to a remote directory (`directory.remote`, which disables the local edge store).

## 3. Wire APIs, Standards & OpenID AuthZEN `1.0` Conformance

- **Default Service Ports**: Authorizer gRPC (`:8282`) and REST (`:8383`, e.g., `/api/v2/policies`); Directory v2 and v3 side-by-side (`Reader`, `Writer`, `Model`, `Importer`, `Exporter`) on gRPC (`:9292`) and REST (`:9393`) ([Directory APIs](https://www.topaz.sh/docs/directory/apis)).
- **Optimistic Concurrency Caveat**: Directory gRPC/REST `SetObject` supports `etag`-based optimistic concurrency control, whereas CLI `topaz directory set` commands intentionally bypass `etag` and overwrite unconditionally ([Directory CLI](https://www.topaz.sh/docs/command-line-interface/topaz-cli/directory)).
- **Native OpenID AuthZEN `1.0`**: Shipped natively across both HTTP REST and gRPC starting in Topaz `v0.32.54` (Feb 2025) and updated to `access` service `v1.0.3` in Nov 2026 (`#781`), supporting single evaluation, batch evaluations, paginated resource/subject search, and structured `context` denial reasons ([AuthZEN in Topaz](https://www.aserto.com/blog/authzen-gartner-iam-and-native-support-in-topaz); [AuthZEN Interop Results](https://authzen-interop.net/docs/scenarios/todo/results/aserto/)).
- **Ecosystem SDKs**: Official SDKs plus community extensions such as Quarkus `quarkus-topaz` `0.3.1` (Dec 15, 2026) providing `Topaz Zanzibar` and `Topaz Security` modules ([Quarkus Extensions](https://quarkus.io/extensions/io.quarkiverse.topaz/quarkus-topaz/)).

## 4. Design Trade-offs, Performance & Failure Modes

| Dimension | Verified Behavior / Fact | Vendor / Competitor Claim & Evidence Boundary |
| --- | --- | --- |
| **Read Latency & Locality** | Local BoltDB memory-mapped reads + in-process OPA evaluation eliminate network round-trips when deployed as a sidecar or local daemon ([Topaz Architecture](https://www.topaz.sh/docs/architecture)). | *Vendor claim*: "lightning-fast" real-time decisions ([topaz.sh](https://www.topaz.sh/)). No independent 2026 public p99 benchmark suite exists comparing `topaz v0.33.32` against SpiceDB `v1.58` / OpenFGA `v1.22`. |
| **Storage Ceiling & Write Contention** | BoltDB (`bbolt`) is an embedded single-writer B+tree file store with no built-in Raft/Spanner multi-shard consensus. Deleting a manifest (`DeleteManifest`) **deletes all data in the directory** ([Model APIs](https://www.topaz.sh/docs/directory/model)). | *Competitor critique (Oso, May 2025)*: Notes BoltDB practical limits (~few GBs) and manual per-tenant sharding ([Oso vs. Aserto](https://www.osohq.com/learn/aserto-vs-oso-technical-comparison)). Treat exact GB thresholds as workload-dependent, but the single-writer/non-distributed architectural ceiling is verified. |
| **Multi-Pod Consistency Lag** | In Kubernetes edge-sync mode (`directory.edge.sync`), pods poll a central directory on a timer (Helm chart example defaults to `intervalMinutes: 1`), creating an eventual-consistency window with no ZedToken causal barrier ([Helm Chart](https://artifacthub.io/packages/helm/topaz/topaz)). | *Competitor critique (Oso)*: Cites 1–2 minute propagation lag on edge sync. Verified as an inherent consequence of polling sync; switching to `directory.remote` removes lag at the cost of network latency and a central SPOF. |
| **List Filtering vs. Policy Negation** | `ds.graph` / `topaz ds search` traverses the ReBAC directory graph directly, whereas Rego ABAC/negation rules (e.g., `not banned`) execute inside OPA at decision time ([Built-ins](https://www.topaz.sh/docs/directory/built-ins)). | *Competitor critique (Oso)*: Highlights that directory-level list filtering does not automatically apply Rego negation rules. Verified architecturally: combining graph search with Rego negation requires post-filtering or encoding the state as a directory relation. |
| **Default Pod Auth & Control Plane Gap** | In the Helm chart, **any caller with pod network access can reach gRPC/REST endpoints by default** unless API keys/mTLS/NetworkPolicies are configured ([Helm Chart](https://artifacthub.io/packages/helm/topaz/topaz)). No open-source replacement exists for Aserto's retired multi-tenant SaaS console ([Start with Identity](https://startwithidentity.com/vendors/authorization/aserto/)). | Verified operational hazards requiring explicit hardening (`NetworkPolicy`, API keys, GitOps OCI rollout, and external decision-log shipping) before production use. |

## 5. Comparison vs. SpiceDB, OpenFGA, Oso, and Cedar (Late 2026)

| Engine | Model | Storage & Consistency | OpenID AuthZEN `1.0` | Embeddable in Rust/Wasm/Android? | Governance & Bus Factor (Dec 2026) |
| --- | --- | --- | --- | --- | --- |
| **Topaz `v0.33.32`** | Hybrid **OPA Rego (ABAC/RBAC) + Zanzibar ReBAC** | Embedded **BoltDB** (local sidecar) or remote gRPC directory; polling sync (`edge.sync`) | **Native** REST + gRPC (`access v1.0.3`, batch + search) | **No** (Go daemon; Linux/macOS/Windows) | Apache-2.0; Aserto SaaS shut down May 2025; ~20 contributors; monorepo consolidated Nov 2026 |
| **SpiceDB `v1.57–1.58`** | Pure **Zanzibar ReBAC** + CEL caveats | Postgres, CockroachDB, Spanner, MySQL; **ZedToken** causal consistency + Postgres FDW | Partial / adapter-based (gaps tracked in sibling note) | Embedded Go/SQLite mode exists, not native Rust/Wasm | Apache-2.0; AuthZed commercial backing |
| **OpenFGA `v1.22+`** | **Zanzibar ReBAC** + conditional tuples | Postgres, MySQL, SQLite (dev) | Native / active CNCF interop | Go server (no native Rust/Wasm library) | CNCF Incubating (Okta core maintainer) |
| **Oso Cloud / Polar** | Unified **Polar** logic (ReBAC + ABAC + negation) | Managed cloud + local SQL filtering cells | Emerging | Proprietary SaaS / local SDKs | Acquired by Tiny (Oct 2026) |
| **Cedar `v4.12` / Cedarling** | **PBAC / ABAC** (strongly typed, formally verified) | Stateless / JSON entity store in memory | Via PEP wrapper | **Yes** (native Rust, Wasm, Android/JNI) | Apache-2.0; AWS + Linux Foundation ecosystem |

## 6. Cross-Platform, Wasm, Android & Edge Implications

- **Android & Browser/Wasm (`id`)**: Because `topazd` is a Go process coupled to a local memory-mapped BoltDB file, it **cannot** be embedded in-process inside an Android APK (`id` mobile) or a Cloudflare Worker isolate. On constrained/offline clients, either (a) compile pure Rego (without `ds.*` BoltDB built-ins) to OPA Wasm, or (b) use Rust-native **Cedar / Cedarling** for in-process client policy checks and talk to a server-side PDP over **OpenID AuthZEN `1.0`** when online.
- **Cloudflare Workers / Edge**: Workers cannot mount BoltDB; however, Workers can act as an AuthZEN PEP calling a nearby Topaz or SpiceDB/OpenFGA PDP over HTTPS/mTLS.
- **Talos Linux / Kubernetes (`Fleet` / Homelab)**: Topaz's single-binary OCI container (`linux/amd64`, `linux/arm64`) with OCI-bundled policies and SPDX SBOMs fits Talos immutable nodes cleanly as a sidecar or DaemonSet — provided `NetworkPolicy` + API key auth are locked down and `directory.edge.sync` staleness is acceptable for the workload.

## 7. Concrete Relevance to `Fleet`, `id`, `Super`, and `Launchpad`

1. **Use Topaz as an AuthZEN `1.0` Reference PDP & Local Dev Harness — Not the Primary Multi-Tenant `Fleet` Datastore**: Because Topaz ships native AuthZEN `1.0` (single, batch, and search) plus OCI policy bundles in one container with zero external DB setup, it is an ideal **CI/local contract-test PDP** for validating `id` and `Fleet` AuthZEN PEP middleware before wiring up SpiceDB/OpenFGA.
2. **Keep SpiceDB (Central ReBAC) + Cedar/Cedarling (Local/Wasm/Android) as the Primary Split**: For `Fleet`/`Super` multi-tenant authorization requiring strong causal consistency (ZedTokens), Postgres/CockroachDB durability, and SQL list filtering (Postgres FDW), **SpiceDB** remains stronger than Topaz's single-writer BoltDB. For `id` offline/mobile/Wasm guardrails, **Cedar/Cedarling** avoids a Go daemon boundary.
3. **Where Topaz Wins Directly (`Launchpad` / Single-Node Homelab)**: For a single-node or low-write homelab service (e.g., an internal `Launchpad` control plane or MCP tool-call gateway on Talos where policies blend Rego ABAC rules with a small <100 MB relationship graph), Topaz's single-process BoltDB + OCI policy bundle avoids operating both OPA *and* a separate Zanzibar cluster.

## 8. Follow-Up Research & Newly Queued Candidates

- **`pgEdge` / `Spock`** (multi-master active-active PostgreSQL logical replication for geo-distributed edge databases)
- **`JuiceFS`** (POSIX distributed filesystem over Cloudflare R2 / GCS + TiKV/FoundationDB/Postgres metadata for Kubernetes & AI/Comfy workloads)
- **`Flatcar Container Linux` & `Kairos`** (immutable Kubernetes OS alternatives to Talos Linux)
- **`Fjall`** (pure-Rust LSM-tree embedded KV engine vs. RocksDB/redb/SlateDB for `id` and edge nodes)
- **Open Policy Registry (`opcr`) & OCI Artifact Signing (`cosign` / Sigstore)** for Rego and Cedar policy supply chains

## References

1. [GitHub — `aserto-dev/topaz` (Monorepo, Architecture, CLI & Container Overview)](https://github.com/aserto-dev/topaz)
2. [GitHub — `aserto-dev/topaz` Releases (`v0.33.25`–`v0.33.32`, OPA `v1.23.2`, Monorepo Consolidation `#791`, Batch/Import/Export `#803`–`#806`, Dec 2026)](https://github.com/aserto-dev/topaz/releases)
3. [Aserto Blog — _The final chapter for Aserto_ (Omri Gazitt & Gert Drapers, Apr 27, 2025; May 31, 2025 SaaS Shutdown)](https://www.aserto.com/blog/the-final-chapter-for-aserto)
4. [Start with Identity — _Aserto (Discontinued): Status and Alternatives_ (Checked Dec 26, 2026)](https://startwithidentity.com/vendors/authorization/aserto/)
5. [FAUN — _Aserto vs Topaz: Authorization Engines Comparison (2026)_](https://faun.dev/toolbox/aserto-vs-topaz/)
6. [Topaz Docs — _Architecture_ (Embedded OPA, BoltDB Directory, Built-ins, Decision Logs)](https://www.topaz.sh/docs/architecture)
7. [Topaz Docs — _Directory APIs_ (v2/v3 gRPC `:9292` & REST `:9393`)](https://www.topaz.sh/docs/directory/apis)
8. [Topaz Docs — _Model APIs_ (`aserto.directory.model.v3` Manifest DSL & `DeleteManifest` Behavior)](https://www.topaz.sh/docs/directory/model)
9. [Topaz Docs — _Built-in Functions_ (`ds.check`, `ds.checks`, `ds.graph`, `ds.object`)](https://www.topaz.sh/docs/directory/built-ins)
10. [Topaz Docs — _Authorization Policy_ (RBAC, ABAC, ReBAC in Rego)](https://www.topaz.sh/docs/policies)
11. [Topaz Docs — _Decision Logs_ (OCI Bundles & `aserto_decision_log` OPA Plugin)](https://www.topaz.sh/docs/decision-logs)
12. [Topaz Docs — _Directory CLI Commands_ (`etag` Optimistic Concurrency Caveat)](https://www.topaz.sh/docs/command-line-interface/topaz-cli/directory)
13. [Aserto Blog — _AuthZEN, Gartner IAM, and native support in Topaz_ (Feb 28, 2025)](https://www.aserto.com/blog/authzen-gartner-iam-and-native-support-in-topaz)
14. [OpenID AuthZEN Interop — _Aserto / Topaz Interop Results_](https://authzen-interop.net/docs/scenarios/todo/results/aserto/)
15. [Artifact Hub — `aserto/topaz` Kubernetes Helm Chart (Edge Sync, Remote Directory, Default Auth Caveat)](https://artifacthub.io/packages/helm/topaz/topaz)
16. [Oso — _Aserto vs Oso Technical Comparison_ (May 23, 2025; Competitor Critique on BoltDB Size, Edge Sync Lag & List-Filtering Negation)](https://www.osohq.com/learn/aserto-vs-oso-technical-comparison)
17. [Quarkus Extensions — `quarkus-topaz` `0.3.1` (Dec 15, 2026)](https://quarkus.io/extensions/io.quarkiverse.topaz/quarkus-topaz/)
18. [pkg.go.dev — `github.com/aserto-dev/topaz/topaz-backup/internal/plugins/boltdb`](https://pkg.go.dev/github.com/aserto-dev/topaz/topaz-backup/internal/plugins/boltdb)
