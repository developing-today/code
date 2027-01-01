# ArangoDB `3.12` to `4.0.0` (2025–2026): V8/Foxx Removal, RocksDB `9.6`, Vector Indexes, BSL 1.1 & 100 GB Cap, `kube-arangodb` `1.4.8`, and Comparison vs. Neo4j, Spanner Graph, and SurrealDB for `atlas` and `fleet` (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b195`)
- **Last verified**: 2026-12-30
- **Tracking**: `Refs #20785`
- **Primary targets**: `atlas`, `fleet`, `id`, `super`, `launchpad`, Talos/Kubernetes Homelab
- **Related catalog notes**:
  - [Google Cloud Spanner Graph & ISO GQL (2025–2026)](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
  - [Neo4j (2025–2026): CalVer, Cypher 25, Infinigraph, Property Sharding, GQL & PBAC](./neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026.md)
  - [SurrealDB `3.0`–`4.0` (2026): Reworked Graph Engine, pgwire, Surrealism Wasm & SurrealKV](./surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md)
  - [Memgraph `3.8`–`3.15` (2025–2026): C++ Graph DB, Supernode Writes, MemGQL & Vector Single-Store](./memgraph-38-to-315-2025-2026-cpp-graph-db-supernode-writes-memgql-federation-vector-single-store-and-mcp-server-2026.md)
  - [TypeDB 3 (2025–2026): Rust Polymorphic Graph, TypeQL 3, RocksDB, Vectors & MPL-2.0](./typedb-3-2025-2026-rust-polymorphic-graph-typeql-3-rocksdb-vectors-and-mpl2-2026.md)
  - [Oxigraph `0.5.13`: Rust RDF 1.2 / SPARQL 1.2 Graph DB, RocksDB & Wasm](./oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026.md)
  - [NebulaGraph v3 Community vs. v5 Enterprise & Nov 2026 Developer Edition](./nebulagraph-v3-community-vs-v5-enterprise-and-nov-2026-developer-edition-iso-gql-multi-raft-rocksdb-sharding-k8s-operator-and-vs-dgraph-neo4j-spanner-graph-for-atlas-and-fleet-2026.md)

## Executive Summary

Between 2024 and December 2026, ArangoDB underwent two simultaneous transformations: a **commercial/licensing pivot** (rebranding to **Arango** at `arango.ai`, shifting `>= 3.12` from Apache-2.0 to **BSL 1.1** with a **100 GB Community Edition cluster cap** and commercial-use licensing requirement, and launching the **Arango Contextual Data Platform 4.0** in March 2026) and a **deep server-side simplification** culminating in **ArangoDB `4.0.0`** on **December 14, 2026** ([endoflife.date/arangodb](https://endoflife.date/arangodb); [ArangoDB 4.x Incompatible Changes](https://docs.arango.ai/arangodb/stable/release-notes/version-4.x/incompatible-changes-in-4-x/)).

ArangoDB `4.0.0` strips the embedded **V8 JavaScript engine** out of `arangod`—removing **Foxx microservices**, **JavaScript Transactions**, and **user-defined AQL functions (UDFs)**—while also removing the built-in **Aardvark web UI**, legacy **API v0**, **VelocyStream (VST)**, and legacy `fulltext`/`geo1`/`geo2` indexes, standardizing on `RocksDB 9.6.0`, `HTTP/2`, Prometheus metrics, and native **FAISS IVF vector indexes** composable with ArangoSearch and AQL graph traversals ([ArangoDB 4.x Administration HTTP API](https://docs.arango.ai/arangodb/stable/develop/http-api/administration/)). For `atlas`, `fleet`, and `id`, ArangoDB is **not recommended as a core dependency** due to BSL 1.1 commercial/100 GB CE limits, proprietary AQL (no ISO GQL), Linux-only server binaries (no embedded/Wasm story), and an unfixed empty-node shard-resurrection data-loss hazard in `3.11.x`–`3.12.x`; however, its `4.0` engine strip-down and `kube-arangodb` `1.4.8` operator hardening (SeaweedFS backup storage, Karpenter eviction safety, FIPS 140-3 mode) provide concrete operational blueprints.

| Component / Line                    | Verified Late-2026 Version          | Release Date            | Key Status & License                                                                                                                                                                                                                               |
| ----------------------------------- | ----------------------------------- | ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ArangoDB `4.0.x`**                | **`4.0.0`** (`arangodb/core:4.0.0`) | Dec 14, 2026            | Current stable; `RocksDB 9.6.0`, `VPack 0.2.1`, `OpenSSL 3.5.10`, `ICU 64.2`, `jemalloc`; V8/Foxx/Aardvark removed; BSL 1.1 / Enterprise ([endoflife.date](https://endoflife.date/arangodb); [Downloads](https://arango.ai/downloads/)).           |
| **ArangoDB `3.12.x`**               | **`3.12.14`**                       | Mar 2024 – late 2026    | Maintenance line; first BSL 1.1 release; introduced vector indexes (`3.12.6`–`3.12.9+`), parallel AQL, and dropped native macOS/Windows binaries ([ArangoDB 3.12 GA](https://arango.ai/blog/arangodb-3-12-performance-for-all-your-data-models/)). |
| **ArangoDB `3.11.x`**               | **`3.11.14.7`**                     | Final patch Dec 4, 2026 | Last Apache-2.0 line; standard security support ended May 30, 2025 ([endoflife.date](https://endoflife.date/arangodb)).                                                                                                                            |
| **Arango Contextual Data Platform** | **`4.0` GA**                        | Mar 16–17, 2026         | Commercial AI platform layer (AutoGraph, AutoRAG, AQLizer, Graph Visualizer, Ada, BYOC) built atop ArangoDB ([Arango 4.0 GA Blog](https://arango.ai/blog/arango-introduces-contextual-data-platform-4-0/)).                                        |
| **`kube-arangodb` Operator**        | **`1.4.8`**                         | Nov 26, 2026            | Unified CE/EE Kubernetes operator; Go `1.27`, K8s `1.34`–`1.37`, FIPS 140-3 mode, CoreDB RBAC, SeaweedFS storage, Envoy `v1.39.6` ([kube-arangodb Releases](https://github.com/arangodb/kube-arangodb/releases)).                                  |

## 1. Architecture, Storage & Clustering

ArangoDB is a single-binary C++ multi-model database (`arangod`) storing **JSON/VelocyPack documents**, **property-graph edges** (special document collections indexed on `_from` and `_to`), **ArangoSearch** inverted full-text views, and **vector indexes** atop a single **RocksDB** (`9.6.0` in `4.0.0`) LSM storage engine ([ArangoDB 4.x Administration HTTP API](https://docs.arango.ai/arangodb/stable/develop/http-api/administration/)).

- **Cluster control plane (Agency)**: A 3- or 5-node **Raft** consensus group (`Agent` processes) stores the cluster configuration tree, manages shard leadership transitions, and drives supervision callbacks. Without Agency quorum, cluster coordination stalls ([ArangoDB Cluster Architecture](https://docs.huihoo.com/arangodb/3.3/Manual/Scalability/Architecture.html)).
- **Stateless Coordinators & sharded DB-Servers**: Clients connect to stateless **Coordinators** (over HTTP/2 JSON or VPack), which compile and distribute AQL plans to **DB-Servers** holding shard leaders and synchronous followers governed by `writeConcern` (the legacy `minReplicationFactor` alias was removed in `4.0.0`).
- **Graph sharding topologies (Enterprise-heavy)**: Naive hash-sharded graphs suffer cross-DB-Server network hops during multi-hop traversals. ArangoDB addresses this via **OneShard** databases (co-locating all collections on a single shard for ACID joins—note `BTS-1841`: EnterpriseGraphs cannot be created inside OneShard cluster databases), **SmartGraphs** / **Disjoint SmartGraphs** (sharding vertices and incident edges together by a shared attribute), and **SatelliteGraphs** (replicating small dimension collections to every DB-Server).
- **Query engine (`3.12` -> `4.0`)**: Added **parallel execution within an AQL query**, **local merge joins** for SmartJoins/Satellite collections, **multi-dimensional indexes** (usable as vertex-centric indexes when prefixing `_from` or `_to`), and **ArangoSearch parallelization** ([ArangoDB 3.12 GA](https://arango.ai/blog/arangodb-3-12-performance-for-all-your-data-models/)).

## 2. ArangoDB `4.0.0` (Dec 2026): The Great Engine Strip-Down

Rather than expanding server-side runtimes, ArangoDB `4.0.0` aggressively removed legacy surfaces that inflated memory footprint, upgrade complexity, and CVE exposure ([Incompatible Changes in 4.x](https://docs.arango.ai/arangodb/stable/release-notes/version-4.x/incompatible-changes-in-4-x/); [API Changes in 4.x](https://docs.arango.ai/arangodb/stable/release-notes/version-4.x/api-changes-in-4-x/)):

1. **Server-side V8 JavaScript completely removed**: Eliminates **Foxx microservices**, **JavaScript Transactions**, **AQL user-defined functions (UDFs)**, and the `V8()` AQL function. This also resolves `3.12`'s split Unicode behavior (`BTS-1854`, where C++ core used ICU 64 while V8 used ICU 73; [Known Issues in 3.12](https://docs.arango.ai/arangodb/stable/release-notes/version-3.12/known-issues-in-3-12/)). Multi-statement transactions must now use **Stream Transactions** (with `arangojs` adding async-context `Transaction#stepAsync` and `Database#withTransactionAsync` helpers; [arangojs Releases](https://github.com/arangodb/arangojs/releases)).
2. **Built-in web UI (`/_admin/aardvark`) and legacy statistics removed**: All `--web-interface.*` flags and `_statistics`, `_statistics15`, `_statisticsRaw` system collections are deleted on upgrade; observability moves exclusively to the Prometheus **Metrics API**.
3. **Protocol and deployment consolidation**: Legacy **API v0** (`/_arango/v0`) returns HTTP `404` (v1 only); **VelocyStream (VST)** is replaced by **HTTP/2**; **Active Failover**, **Pregel**, **DC2DC (ArangoSync)**, and **LDAP** were already deprecated/dropped starting in `3.12`.
4. **Index cleanup & strict HTTP validation**: Legacy `fulltext` (`FULLTEXT()`), `geo1`, and `geo2` indexes are dropped automatically on upgrade; `hash` and `skiplist` aliases are migrated to `persistent` (`_migrated` suffix). `POST /_api/collection` now strictly rejects unknown attributes, `null` cluster options, or `replicationFactor: 0` (must use `"satellite"`) with HTTP `400` (`ERROR_BAD_PARAMETER`), and obsolete MMFiles `status`/`statusString` fields are gone.

## 3. Native Vector Indexes, HybridGraphRAG & Vendor Claims

Starting in `3.12` and matured through `3.12.6`–`3.12.9+` into `4.0.0`, ArangoDB embeds **IVF vector indexes** (`type: "vector"`, `dimension`, `nLists`) usable directly in AQL alongside graph traversals and ArangoSearch ([Vector Search in ArangoDB](https://arango.ai/blog/vector-search-in-arangodb-practical-insights-and-hands-on-examples/); [arangojs CHANGELOG](https://arangodb.github.io/arangojs/CHANGELOG)):

- **Verified index capabilities**:
  - Distance metrics: `cosine`, `l2`, and **`innerProduct`** (added in `3.12.6` for unnormalized embeddings).
  - **`storedValues`** (`3.12.7+`): stores payload attributes inside the vector index for pre-filtered ANN retrieval without document fetches.
  - **Lifecycle observability & sparsity** (`3.12.9+`): exposes `trainingState` (`unusable`, `training`, `ingesting`, `ready`), `errorMessage` (e.g., insufficient training vectors for `nLists`), and `sparse: true` to omit documents lacking the vector field.
  - **Single-query HybridGraphRAG**: AQL composes `SEARCH PHRASE(...)` (ArangoSearch BM25), `APPROX_NEAR_COSINE(...)` (vector ANN), and `FOR v, e IN 1..2 OUTBOUND ...` (graph traversal) in one query plan.
- **Verified facts vs. vendor claims**:
  - _Verified_: Arango Contextual Data Platform 4.0 reached GA on March 16–17, 2026, bundling 20+ proprietary AI services (AutoGraph, AutoRAG, AQLizer NL-to-AQL, Visualizer, Ada, BYOC) ([Arango 4.0 Press Release](https://arango.ai/news/arango-launches-contextual-data-platform-4-for-ai-agent-ready-enterprise-data/)).
  - _Unverified vendor marketing claims_: Arango's blog/press numbers—**16x SEARCH parallelization speedup** (I/O-bound), **up to 8x faster than Neo4j**, **30–50% lower integration complexity**, **2–4x faster AI dev cycles**, and **20–35% higher AI decision accuracy**—are self-published vendor claims without independent third-party LDBC/ANN-Benchmarks reproduction ([ArangoDB 3.12 GA](https://arango.ai/blog/arangodb-3-12-performance-for-all-your-data-models/); [Arango 4.0 GA Blog](https://arango.ai/blog/arango-introduces-contextual-data-platform-4-0/)).

## 4. Licensing Evolution: BSL 1.1 & the 100 GB Community Cap

Beginning with `3.12` (2024, clarified March 2025), ArangoDB replaced Apache-2.0 with the **Business Source License (BSL 1.1)**, converting each release to Apache-2.0 after **four years** ([ArangoDB Licensing Update](https://arango.ai/blog/update-evolving-arangodbs-licensing-model-for-a-sustainable-future/); [ArangoDB Licensing Evolution](https://arango.ai/blog/evolving-arangodbs-licensing-model-for-a-sustainable-future/)):

- **Commercial restriction**: Using Community Edition (`>= 3.12`) for **commercial purposes** or distributing/monetizing it with software requires a commercial agreement with ArangoDB.
- **100 GB aggregate cluster cap**: Community Edition clusters exceeding **100 GB aggregate data** cannot upgrade to BSL-governed `>= 3.12` CE builds without a commercial license.
- **Operator enforcement**: While `kube-arangodb` itself retained its licensing terms, Arango explicitly documented that the operator **automatically enforces licensing** based on the managed ArangoDB version ([ArangoDB Licensing Update](https://arango.ai/blog/update-evolving-arangodbs-licensing-model-for-a-sustainable-future/)).

## 5. Kubernetes Operations (`kube-arangodb` `1.4.8`) & Security Advisories

The `arangodb/kube-arangodb` operator saw major architectural consolidation and security hardening across `v1.4.0`–`v1.4.8` in 2026 ([kube-arangodb Releases](https://github.com/arangodb/kube-arangodb/releases)):

- **Platform consolidation (`v1.4.4`–`v1.4.8`)**: Merged the Enterprise operator module into Community (`v1.4.4`), dropped Driver V1 plus legacy ArangoML, Analytics, Apps, and `ArangoDeploymentReplication` CRDs, added **SeaweedFS storage mode** (`v1.4.6`), **Karpenter `do-not-disrupt`/`do-not-evict`** awareness for `rotate-on-profile-change` (`v1.4.8`), **CoreDB RBAC (`rbac-coredb`)**, **Envoy xDS/ADS dynamic push**, AWS ALB OIDC (`x-amzn-oidc-data`), **FIPS 140-3 runtime gating (`GODEBUG=fips140=only`)** switching MD5/SHA-1/nonce paths to SHA-224/SHA-256/AES-GCM random nonces (`v1.4.8`), and Kubernetes `1.34`–`1.37` support (Go `1.27`).
- **Verified 2026 CVEs & security fixes**:
  - **`CVE-2026-111497` (CISA KEV, Envoy Brotli RCE)**: Fixed in `kube-arangodb` `v1.4.7` (Nov 3, 2026) by bumping the bundled Bazel-built Envoy gateway image to `v1.39.6` (note: version-based scanners missed the statically linked Brotli bug).
  - **`CVE-2026-111943` (Go `crypto/x509` MITM)** & **`CVE-2026-116587` (`go-jose` JWK RSA DoS)**: Fixed in `v1.4.7` via Go `1.26.10` and `go-jose/v4` `4.1.6` (earlier `v1.4.3` cleared `CVE-2026-34986` and `CVE-2026-33186`).
  - **RBAC privilege escalation & unauthenticated refresh** (fixed in `v1.4.8`, Nov 26, 2026): `CreateToken` previously trusted caller-supplied user/roles instead of authorizing against the verified caller identity and per-group `authentication:CreateTokenGroup`, and `/_management/permissions/refresh` refreshed authorization pools without authentication/RBAC checks.

## 6. Operational Failure Modes & Caveats

Verified from [Known Issues in ArangoDB 3.12](https://docs.arango.ai/arangodb/stable/release-notes/version-3.12/known-issues-in-3-12/):

1. **Empty DB-Server resurrection causes cluster-wide data loss** _(unfixed in `3.11.x`–`3.12.x`, added Jan 2025)_: If a DB-Server is brought back with an empty data directory (e.g., accidental PVC wipe or ephemeral disk rebuild on Talos/K8s), shard moves or failover can elect it leader and replicate the empty state across followers.
2. **RocksDB `.sst` file descriptor exhaustion** _(`3.12.6`–`3.12.7`, `arangodb/arangodb#22181`, fixed in `3.12.7-1`/`3.12.8`)_: Enabling `--rocksdb.partition-files-for-documents=true` by default created separate `.sst` files per collection/shard, exhausting OS file descriptors under high write loads.
3. **AQL `FILTER` optimizer wrong results / crash** _(`3.12.10`–`3.12.11`, `arangodb/arangodb#23311`, fixed in `3.12.11-1`)_: Redundant-condition elimination ignored variable references inside object/array literals when comparing the same attribute twice in one `FILTER`.
4. **Cross-shard & API footguns**: ArangoSearch `BM25`/`TFIDF` scores diverge between single-server and multi-shard clusters (`backlog#508`); collection schema updates propagate asynchronously across shards (briefly admitting non-conforming documents); and `/_api/batch` drops `x-arango-trx-id`, breaking Stream Transactions (`#13552`).

## 7. Standards, Portability & Cross-Platform/Wasm/Android Implications

- **Query language lock-in**: ArangoDB uses proprietary **AQL**, not **ISO/IEC 39075 GQL**, Cypher, or SPARQL 1.2. Teams standardizing on ISO GQL across Spanner Graph, Neo4j, or NebulaGraph gain zero query portability with AQL.
- **No embedded, Wasm, or Android server**: `3.12+` dropped native macOS and Windows server binaries in favor of Linux containers (`arangodb/core:4.0.0`). Unlike Oxigraph, LadybugDB, or SurrealDB (`Surrealism` Wasm), ArangoDB cannot embed inside `id` (Rust/Android/Wasm) or Cloudflare Workers. Client access from browsers/Node/Bun/Next.js 15 relies on HTTP/2 via `arangojs` ([arangojs Releases](https://github.com/arangodb/arangojs/releases)).

## 8. Comparison & Concrete Relevance to `atlas`, `fleet`, `id`, `super`, `launchpad`

| Dimension                     | **ArangoDB `4.0.0`**                        | **Spanner Graph**                      | **Neo4j (2025–2026)**             | **SurrealDB `3.x`–`4.0`**                  | **TypeDB `3` / Oxigraph**                            |
| ----------------------------- | ------------------------------------------- | -------------------------------------- | --------------------------------- | ------------------------------------------ | ---------------------------------------------------- |
| **License (OSS)**             | **BSL 1.1** (100 GB CE cap; commercial fee) | Managed GCP (Enterprise tier)          | GPLv3 CE / Commercial EE          | BSL 1.1 (4-yr Apache-2.0)                  | **MPL-2.0** (TypeDB) / **Apache-2.0/MIT** (Oxigraph) |
| **Query Standard**            | Proprietary **AQL**                         | **ISO GQL** + SQL interop              | Cypher 25 + **ISO GQL**           | SurrealQL + ISO GQL                        | TypeQL 3 / **SPARQL 1.2 + RDF 1.2**                  |
| **Multi-Model / Vector**      | Doc + Graph + ArangoSearch + FAISS IVF      | Relational + Graph + Vector + Fulltext | Graph + Vector                    | Doc + Graph + Vector + pgwire              | Polymorphic ER / RDF + RocksDB                       |
| **Embedded / Wasm**           | No (Linux C++ server only)                  | No (Cloud)                             | No (JVM server)                   | Yes (Rust / SurrealKV / Wasm)              | Yes (Oxigraph Rust + Wasm)                           |
| **Fit for `atlas` / `fleet`** | **Avoid as core DB** (BSL, AQL, no Wasm)    | Strong managed scale for `atlas`       | Strong graph ecosystem, heavy JVM | High ergonomics, BSL + correctness caveats | **Strongest OSS/Rust fit** for `atlas` & `id`        |

### Actionable Takeaways for Our Projects

1. **Keep `atlas`, `fleet`, and `id` off ArangoDB**: Between BSL 1.1's commercial-use restriction + 100 GB CE cap, proprietary AQL, Linux-only server footprint, and the unfixed empty-node shard-resurrection hazard, ArangoDB adds licensing and operational risk without beating **Oxigraph + TypeDB 3** (permissive Rust/Wasm/RDF/polymorphic graph) or **Spanner Graph** (managed ISO GQL + SQL) for `atlas`.
2. **Adopt the `4.0` engine-boundary lesson**: ArangoDB's removal of server-side V8, Foxx, and Aardvark in `4.0.0` validates keeping embedded JS runtimes and admin UIs _out_ of core storage binaries (`id`, `super`) to avoid ICU/runtime drift and shrink CVE surfaces.
3. **Borrow `kube-arangodb` `1.4.8` operator patterns for Talos/Homelab**: When hardening stateful operators on Talos/K8s (`fleet`, LINSTOR/SeaweedFS), replicate three concrete patterns from `kube-arangodb 1.4.6`–`1.4.8`: (a) **SeaweedFS S3 backup integration**, (b) **Karpenter `do-not-disrupt` / `safe-to-evict=false` guards** during config-checksum pod rotations, and (c) **explicit caller-identity + per-group authorization** on any token-minting or policy-refresh sidecar endpoint.
4. **Prevent empty-volume leader election**: Any Raft/replicated stateful service we run on Talos/K8s must persist a node identity marker or refuse cluster rejoin with an empty data volume to avoid ArangoDB's empty-DB-Server data-loss class.

## 9. Newly Encountered Related Topics & Follow-Up Queue

- **ArcadeDB (2025–2026)**: Apache-2.0 multi-model graph/document/KV/vector database frequently cited as a permissive OSS migration target from Neo4j and BSL-licensed ArangoDB ([ArcadeDB 2026 Neo4j Alternatives](https://arcadedb.com/blog/neo4j-alternatives-in-2026-a-fair-look-at-the-open-source-options/)).
- **Aserto Topaz & Apache CouchDB `3.4`/`3.5`**: Verified 0/0 catalog gaps in Lane 4's AuthZ (OPA + ReBAC) and decentralized multi-master database scopes for upcoming runs.
