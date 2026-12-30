# TerminusDB 12.0 to 12.1 RC (Dec 2026): Git-Versioned Knowledge Graph, Rust Succinct Store, WOQL Datalog, GraphQL Subscriptions, Embedded VectorLink 2.0, and MCP for Atlas and Fleet

- **Status**: Researched (`2026-12-30`)
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Primary Targets**: `atlas`, `fleet`, `super`, `id`, `launchpad`
- **Tracking**: `Refs #20785`
- **Next Refresh**: `2027-03-30` (post-TerminusDB 12.1 GA and cluster/enterprise benchmark verification)

## Executive Summary

**TerminusDB** is an open-source (Apache-2.0 core) document-and-knowledge-graph database that applies Git-style immutable version control—commits, branches, diffs, patches, merges, squashes, rebases, clone, push, and pull—to typed RDF triple graphs exposed as JSON/JSON-LD documents ([TerminusDB GitHub](https://github.com/terminusdb/terminusdb), [What is TerminusDB?](https://terminusdb.com/docs/terminusdb-explanation/)). Originally created at Trinity College Dublin (v1.0 in October 2019), stewardship transitioned in 2025 to **Gettier** (formerly DFRNT), which shipped **TerminusDB 12.0** in December 2025 (adding rational high-precision decimal arithmetic and unstructured `sys:JSON` alongside closed-world schemaful documents) and an aggressive **TerminusDB 12.1** release-candidate cycle (`12.1.0-rc1` through `12.1.0-rc9` in November–December 2026) ([TerminusDB 12 Release Blog](https://terminusdb.com/blog/2025-12-08-terminusdb-12-release/), [TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)).

TerminusDB 12.1 represents a structural pivot toward a Rust-led runtime and AI-agent/operational readiness: it moves the HTTP webserver to **Rust**, embeds **VectorLink 2.0** (full-text + vector hybrid search across commits) as a built-in Rust plugin, adds **GraphQL Subscriptions over SSE**, ships a **local MCP server** (`/llms.txt`), restores the built-in web dashboard (`/dashboard`, `/app/admin`, `/app/data`) with static plugin support, introduces 13 fine-grained capability actions (`#2617`) including `Role/executor`, and upgrades temporal storage (`xdd:dateTimeInterval` with Allen interval algebra `#2607` and arbitrary-precision `xsd:duration` `#2620`) ([TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/), [Built-in Dashboard Docs](https://terminusdb.com/docs/dashboard/)).

For `developing-today/code`, TerminusDB is **not** a drop-in replacement for high-throughput OLTP SQL, multi-region Spanner/CockroachDB, or Zanzibar ReBAC (`id`), nor is it an embeddable Wasm/Android in-process store like [Oxigraph](./oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026.md). Its high-leverage niche is **branch-review-merge knowledge graphs, ontology/schema-governed configuration, and tamper-evident GraphRAG/audit corpora** in **Atlas** and **Fleet**—where reviewing structured diffs before merging and querying exact historical commits matter more than raw write TPS.

## Architecture & Internals

### 1. Immutable Succinct Delta Layers (`terminus-store` in Rust)
Instead of mutating B-trees or LSM tables in place, TerminusDB decomposes JSON documents into RDF triples stored as **content-addressed, immutable delta layers** ([What is TerminusDB?](https://terminusdb.com/docs/terminusdb-explanation/)). Each commit appends a new delta layer recording additions and removals relative to its parent layer:
- **Lock-free concurrency**: Readers traverse an immutable layer stack without blocking writers; writers build a new delta layer and atomically advance the branch head pointer ([What is TerminusDB?](https://terminusdb.com/docs/terminusdb-explanation/)).
- **Succinct encoding & memory footprint**: Vendor documentation cites an average memory footprint of **~13 bytes per triple** on billion-triple benchmarks (*vendor claim; independent 2026 third-party benchmarks remain scarce*), relying on succinct delta-layer archives and periodic **delta rollup** to compress deep layer stacks and bound read amplification ([What is TerminusDB?](https://terminusdb.com/docs/terminusdb-explanation/), [TerminusDB — Wikipedia](https://en.wikipedia.org/wiki/TerminusDB)).
- **Storage layout (`12.1.0-rc3`)**: `TERMINUSDB_STORE` is now the canonical storage root, housing the graph store at `<root>/db` and the embedded VectorLink index at `<root>/vectorlink`. Default local paths migrated from cwd-relative `./storage/db` to `~/.terminusdb/db` (`TERMINUSDB_SERVER_DB_PATH` remains a legacy override for `db` only) ([TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)).

### 2. Hybrid Rust + Prolog Query & Serving Stack
TerminusDB historically combined a Rust storage engine (`terminus-store`) with a Prolog-based schema/WOQL logic engine. Across 12.0–12.1, the serving and indexing perimeter has steadily shifted into Rust:
- **Rust Webserver (`12.1.0-rc1`)**: Replaced the legacy HTTP server layer with a Rust webserver for higher connection concurrency, real HTTP status codes on streaming document endpoints (fixing prior blanket `200` responses), request gating until startup components are ready (`#2583`), and proper non-zero exit codes on bind/startup errors ([TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)).
- **Rust GraphQL Engine + SSE Subscriptions**: Auto-generates a GraphQL schema from the database's JSON schema, adding **GraphQL Subscriptions over Server-Sent Events (SSE)** for fan-out listeners (`12.1.0-rc1`), subclass interface fragments (`... on MyClass { field }`, `12.1.0-rc3`), and generic relationship filters (`#2607`) ([TerminusDB at a Glance](https://terminusdb.com/docs/at-a-glance/), [TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)).
- **WOQL (Web Object Query Language)**: A Datalog-based logic and graph query language supporting unification, recursive path queries, goal-seeking inference, and (in `12.1.0-rc2`) `triple_relation` for point-aware **Allen interval algebra** directly at the stored-triple seam ([TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)).
- **Embedded VectorLink 2.0 (`#2556`)**: Runs as a built-in core Rust plugin (opt-in via `TERMINUSDB_STORE` or `VECTORLINK_DATA_DIR`) providing hybrid full-text + vector search with automatic templated embeddings over JSON documents and optional local embedding models without external API keys ([TerminusDB GitHub](https://github.com/terminusdb/terminusdb), [TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)).

### 3. Schema Model, Git-for-Data & Provenance
- **Closed-world JSON schema + raw `sys:JSON`**: Every transaction validates writes against a versioned JSON schema (types, inheritance, subdocuments, cardinality, `@unfoldable` frames, `@shared` arbitrary IRIs with cascading delete semantics, and `@metadata`) while 12.0+ also supports schema-less raw JSON blobs stored as RDF internally with faithful readback in `12.1.0-rc3` ([TerminusDB GitHub](https://github.com/terminusdb/terminusdb), [TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)).
- **Git semantics & provenance**: Supports branch, merge, diff, patch, squash, reset, rebase (with conflict resolution in 12.1 RCs), and clone/push/pull between instances. `12.1.0-rc4` explicitly records merge and branch provenance in the commit graph, and `12.1` overhauls schema migrations (`#2604`) to preserve instance data across inferrable weakening migrations ([TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/), [Alpina Tech 2026 Review](https://alpina-tech.com/terminuscms/)).
- **Access Control (`#2617`)**: `12.1.0-rc2` adds 13 system-schema capability actions (`search`, `search_snippets`, `reindex_write`, `woql_exec` family, `woql_instance_*`, `woql_schema_*`) and a built-in `Role/executor` for executable data products.

## History, Stewardship & Release Cadence

| Milestone | Date | Key Technical / Ecosystem Shift |
|---|---|---|
| **TerminusDB 1.0** | Oct 2019 | Initial open-source release (GPLv3 server, Apache-2.0 clients) spun out of Trinity College Dublin ([Wikipedia](https://en.wikipedia.org/wiki/TerminusDB)). |
| **v4–v11** | 2020–2024 | Relicensed core to Apache-2.0; JSON schema (v10); Rust GraphQL engine & layer archive format; dashboard removed in 11.2; TerminusCMS later discontinued as a standalone brand ([Built-in Dashboard Docs](https://terminusdb.com/docs/dashboard/), [Alpina Tech](https://alpina-tech.com/terminuscms/)). |
| **Gettier Stewardship** | 2025 | **Gettier** (formerly DFRNT) assumed stewardship of the open-source project ([What is TerminusDB?](https://terminusdb.com/docs/terminusdb-explanation/)). |
| **TerminusDB 12.0** | Dec 2025 | Rational high-precision decimals (financial/industrial), raw `sys:JSON` with versioning, `@unfoldable` / `@shared` / `@metadata` ([TerminusDB 12 Blog](https://terminusdb.com/blog/2025-12-08-terminusdb-12-release/)). |
| **TerminusDB 12.1 RCs** | Nov–Dec 2026 | `rc1`–`rc9`: Rust webserver, embedded VectorLink 2.0 hybrid search, GraphQL SSE subscriptions, local MCP server, restored `/dashboard` + `/app/admin` + `/app/data` modeller, 13 capability actions (`#2617`), Allen interval algebra (`#2607`), `xsd:duration` fix (`#2620`), merge provenance (`rc4`) ([TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)). |

## Failure Modes, Caveats & Operational Trade-Offs

1. **Clustering & HA are Enterprise-gated**: The open-source Apache-2.0 server is a **single-node** database (`port 6363`); clustering, higher write-throughput optimizations, fast commit-history queries, and API-driven data-product backup/restore are listed under **TerminusDB Enterprise**, and managed cloud hosting was still listed as not generally available as of December 2026 ([TerminusDB GitHub](https://github.com/terminusdb/terminusdb), [Alpina Tech](https://alpina-tech.com/terminuscms/)).
2. **Concurrent VectorLink lock contention**: If two processes point at the same `TERMINUSDB_STORE`, the second instance detects the embed-cache lock, disables the cache, skips startup cleanup, refuses all index writes, and degrades to read-only search ([TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)). Multi-replica Kubernetes deployments must not share a RWX PVC across active writers.
3. **Wire-format & capability breaking changes in 12.1**:
   - Diff/patch wire format changes in 12.1 to address non-canonical JSON and decimal patch failures (`#2442` / `#2462`)—mixed 12.0/12.1 patch pipelines should upgrade together ([Issue #2442](https://github.com/terminusdb/terminusdb/issues/2442)).
   - Custom RBAC roles lacking the new `search` capability lose access to search endpoints on upgrade, and any existing branch literally named `@logic` becomes capability-gated (`#2617`) ([TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)).
4. **Historical `xsd:duration` silent truncation (pre-12.1)**: Prior fixed-width duration encoding silently capped values at `P255D` without a range check; fixed in `12.1.0-rc2` (`#2620`) with backward-compatible reads ([TerminusDB 12.1 Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)).
5. **Ecosystem & WOQL learning curve**: With ~3.5k GitHub stars, a small community, and a proprietary Datalog dialect (WOQL) rather than SPARQL 1.2 or ISO GQL, teams must isolate WOQL behind a thin typed API layer rather than exposing it directly to application developers ([Alpina Tech](https://alpina-tech.com/terminuscms/)).
6. **Delta rollup latency & storage growth**: Uncompacted long commit chains increase traversal cost across delta layers; operators must schedule periodic layer rollups and monitor disk usage on high-churn write workloads.

## Standards, Protocols & Cross-Platform / Wasm / Android Implications

- **Standards alignment**: Uses RDF triples, JSON-LD document framing, XSD datatypes (with lexical ISO 8601 intervals and arbitrary-precision durations in 12.1), GraphQL + SSE, OpenAPI HTTP REST, JSON Schema export, and MCP (`/llms.txt`). Does **not** natively speak SPARQL 1.2 or ISO GQL.
- **Cross-platform / Wasm / Android**: Because TerminusDB is a native server combining Rust and Prolog runtimes, it **does not compile to WebAssembly or run embedded in-process on Android/iOS** (unlike [Oxigraph](./oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026.md) or embedded SQLite/CozoDB). However, because its entire control and data plane is **HTTP-native** (REST + GraphQL + SSE), Cloudflare Workers, browser apps, Android clients, and **Roc** services can talk to a TerminusDB server over plain HTTPS without native C/Rust database drivers—official clients exist for JavaScript/TypeScript (browser + Node) and Python, with community clients for Rust and Elixir ([TerminusDB GitHub](https://github.com/terminusdb/terminusdb)).

## Comparison with Adjacent Catalog Systems

| System | Data Model | Versioning / Time Model | Query / Standards | Embedded / Wasm / Edge | Best Fit in `developing-today/code` |
|---|---|---|---|---|---|
| **TerminusDB 12.1** | Typed JSON-LD docs over RDF triples + VectorLink 2.0 | Git-like branches, commits, diffs, patches, rebase, merge provenance | HTTP Document API, GraphQL+SSE, WOQL Datalog, MCP | Server-only (HTTP-native clients; no Wasm server) | **Atlas** versioned knowledge graphs, schema-checked ontology/config PRs, auditable GraphRAG |
| **[XTDB v2](./xtdb-v20-to-221-2025-2026-bitemporal-sql-arrow-adbc-flight-sql-postgres-17-cdc-pipelined-leader-election-and-time-cell-compaction-for-fleet-and-atlas-2026.md)** | Schema-on-read relational/document tables | Automatic **bitemporal** (`valid_time` + `system_time`), no Git branches | SQL, Arrow ADBC / Flight SQL, PG wire | JVM server (object-store backed) | **Fleet/Atlas** bitemporal audit ledgers and SQL analytics |
| **[Dolt 2.0 / Doltgres 1.0](./dolt-20-and-doltgres-10-ga-prolly-tree-versioned-sql-archive-gc-and-decentralized-branch-merge-2026.md)** | Relational SQL (Prolly trees) | Full Git-like branches, cell-level 3-way merge, push/pull | MySQL / PostgreSQL SQL | Go server / embedded Go | Versioned relational datasets & SQL branch/merge workflows |
| **[Oxigraph 0.5](./oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026.md)** | Pure RDF 1.2 triple/quad store (RocksDB) | No native Git branching | SPARQL 1.2, RDF 1.2 | Rust library + **Wasm** + HTTP | Embedded/Wasm RDF 1.2 & standard SPARQL 1.2 |
| **[SurrealDB 3.x](./surrealdb-33-inline-graph-adjacency-iso-gql-stateless-mcp-and-security-advisories-2026.md)** | Multi-model (doc + inline graph + vector) | Point-in-time/MVCC (no Git-style branch/merge) | SurrealQL, ISO GQL, stateless MCP | Rust server + embedded + Wasm | Unified multi-model app backend with inline graph traversal |
| **[SpiceDB / OpenFGA](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)** | Zanzibar ReBAC relationship tuples | ZedTokens / causal snapshot reads | Check / Expand / Lookup APIs, AuthZEN | Dedicated AuthZ service | **`id` / `fleet`** low-latency runtime authorization |
| **[Dgraph v25](./dgraph-v253-to-v2552-2025-2026-istari-stewardship-predicate-sharding-cve-2026-40173-54061-142181-and-vs-neo4j-memgraph-spanner-graph-for-atlas-2026.md)** | Distributed predicate-sharded graph | MVCC timestamps (no Git branches) | GraphQL, DQL | Distributed Go cluster | Horizontally sharded multi-node graph OLTP |

## Relevance & Actionable Ideas for `developing-today/code`

1. **Atlas Versioned Knowledge Graph & GraphRAG Corpus**: TerminusDB 12.1's combination of closed-world JSON schemas, commit-pinned VectorLink 2.0 hybrid search, and built-in MCP server (`/llms.txt`) directly solves "which exact commit did this agent retrieval come from?"—a gap in conventional vector+graph stacks.
2. **Branch-Review-Merge Workflow for Fleet/Super Configuration & Ontologies**: Instead of hand-rolling audit tables and staging databases for structured domain catalogs (e.g., Atlas entity graphs or Launchpad/Fleet policy registries), editors or automated pipelines can write to a feature branch, inspect JSON field-level diffs, and merge atomically after validation.
3. **Single-Writer StatefulSet Discipline on Talos/Kubernetes**: If deployed in homelab or Fleet Kubernetes, run TerminusDB as a single-replica `StatefulSet` on local NVMe/LINSTOR block storage (never RWX shared storage due to VectorLink lock degradation), pin `TERMINUSDB_STORE`, expose GraphQL/REST behind existing gateway AuthZ (e.g., `id` / Zanzibar), and schedule periodic layer rollups + snapshot backups.
4. **Keep `id` Runtime AuthZ on Zanzibar/ReBAC**: Do not conflate TerminusDB's 12.1 internal capability actions (`#2617`) or WOQL reasoning with sub-10ms runtime ReBAC checks—keep runtime authorization in SpiceDB/OpenFGA/Cedar, and reserve TerminusDB for versioned knowledge/metadata authoring.

## Facts vs. Vendor Claims vs. Open Questions

- **Verified Facts**: Apache-2.0 core license; Gettier stewardship since 2025; 12.0 stable (Dec 2025) and `12.1.0-rc1`–`rc9` (Nov–Dec 2026); Rust webserver migration, embedded VectorLink 2.0 (`#2556`), GraphQL SSE subscriptions, local MCP server, restored `/dashboard` + `/app/admin` + `/app/data`, `TERMINUSDB_STORE` layout, 13 capability actions (`#2617`), Allen interval algebra (`#2607`), `xsd:duration` `P255D` fix (`#2620`), and single-node OSS vs. Enterprise clustering boundary.
- **Vendor Claims**: ~13 bytes/triple average memory footprint on billion-triple datasets; enterprise write throughput and commit-history speedups.
- **Open Questions / Gaps for Next Refresh**: Independent 2026/2027 latency and memory benchmarks of the 12.1 Rust webserver + VectorLink 2.0 under concurrent GraphQL SSE fan-out; exact 12.1 GA release date and final diff/patch wire format compatibility notes.

## Primary Citations

- [TerminusDB GitHub Repository (`terminusdb/terminusdb`)](https://github.com/terminusdb/terminusdb)
- [TerminusDB 12.1 Release Notes & Changelog](https://terminusdb.com/docs/releases/12-1-changelog/)
- [What is TerminusDB? Architecture & Overview (Dec 2026)](https://terminusdb.com/docs/terminusdb-explanation/)
- [TerminusDB Features at a Glance (Dec 2026)](https://terminusdb.com/docs/at-a-glance/)
- [TerminusDB Built-in Dashboard (12.1) Documentation](https://terminusdb.com/docs/dashboard/)
- [TerminusDB 12 Release Blog (Dec 2025)](https://terminusdb.com/blog/2025-12-08-terminusdb-12-release/)
- [TerminusDB Issue #2442 — Decimal Patch & 12.1 Wire-Level Diff/Patch Format](https://github.com/terminusdb/terminusdb/issues/2442)
- [Alpina Tech — TerminusDB 12.0/12.1 Independent Architecture & Limits Assessment (Dec 2026)](https://alpina-tech.com/terminuscms/)
- [TerminusDB — Wikipedia](https://en.wikipedia.org/wiki/TerminusDB)
