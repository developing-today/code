# SurrealDB 4.1.0–4.1.5 (Dec 2026): Cheapest-Route Graph Traversals, 1-Bit Vectors, SurrealDS Failover, Live-Query AuthZ Hardening, and Wasmtime 48.0.12

- **Date:** 2027-01-01
- **Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b241-v1`)
- **Tracking:** Refs #20785
- **Scope:** Refresh of SurrealDB from `4.0` through the `4.1.0`–`4.1.5` release line (Dec 8–23, 2026), covering graph/vector engine upgrades, **SurrealDS** object-storage-backed cluster reliability, **SurrealDB Earth** on Cloudflare, AuthZ/session live-query changes, and embedded `wasmtime`/`rquickjs` security updates.

## 1. Release Timeline & Verified Changes (Dec 2026)

Following SurrealDB 4.0 GA (Nov 3, 2026 — which replaced RocksDB/IndexedDB with `SurrealKV`, removed SurrealML, and introduced PostgreSQL/MySQL wire protocols, **SurrealDB Earth** on Cloudflare, and **SurrealDS** for Enterprise clusters) ([SurrealDB 4 GA blog](https://surrealdb.com/blog/surrealdb-4-the-database-and-memory-for-every-agent)), the `4.1` line shipped six releases in December 2026 (`4.1.0` through `4.1.5`) ([SurrealDB database changelog](https://surrealdb.com/changelog/surrealdb)):

- **`4.1.0` (Dec 8, 2026)** ([Release 4.1](https://surrealdb.com/releases/4.1)):
  - **Graph & vector engine:** Adds cheapest-route graph traversals, 1-bit-per-dimension vector index search, faster full-text ranking, and expanded PostgreSQL and MySQL wire-protocol compatibility.
- **`4.1.1` (Dec 17, 2026)** ([4.1.1 release notes](https://surrealdb.com/changelog/surrealdb/4.1.1)):
  - **Permission-aware index scans:** Reads evaluated under table permissions can now use an index for values known only at runtime.
  - **Schema/expression fix:** Fixes nested right-associative `**` power grouping (e.g., `2 ** (3 ** 2)` previously stored as `2 ** 3 ** 2`, which evaluated as `(2 ** 3) ** 2`); affected fields, events, functions, and views must be re-defined from original schema text.
  - **Index & REPL ergonomics:** Blocking `DEFINE INDEX` on an empty table opens roughly one-third fewer storage transactions; `surreal db sql --endpoint memory` defaults to namespace/database `main`.
  - **SurrealDS (Enterprise):** Adds `tls.peer_identity` (`SURREALDS_TLS_PEER_IDENTITY = name` vs. default `certificate`) so CA-renewed peer certificates work without redistributing cert files across nodes (rejecting multi-peer certs), and caps default node log disk budget at `4 GiB` (`SURREALDS_LOG_DISK_BYTES`). Rolling `4.1.0` → `4.1.1` upgrades preserve storage format.
- **`4.1.2` / `4.1.3` (Dec 18–22, 2026)** ([Changelog](https://surrealdb.com/changelog), [4.1.3 release notes](https://surrealdb.com/changelog/surrealdb/4.1.3)):
  - **SurrealDS log-gap recovery:** Allows a recovering Enterprise node to repair a gap in its local log from the group's object storage instead of refusing every recovery attempt.
- **`4.1.4` & `4.1.5` (Dec 23, 2026)** ([4.1.5 release notes](https://surrealdb.com/changelog/surrealdb/4.1.5)):
  - **SurrealDS Enterprise reliability (`4.1.4`–`4.1.5`):** Fixes a three-node cluster failover bug where stopping the leader left the remaining two nodes reporting ready while refusing every transaction; fixes a rare timing fault causing persistent missing-page errors; improves backup validation for restores (operators with pre-`4.1.5` restore-prepared backups should take a fresh backup); fixes vector and full-text indexes triggering excessive compactions to object storage; makes manual `ALTER TABLE/DATABASE/NAMESPACE COMPACT` conditional on pending changes (no longer forcing redundant work); refines read-lease handling, planned shutdown timing, and offline backup verification.
  - **AuthZ, sessions & embedded JS (`4.1.5`, all editions):**
    - **Live queries:** Re-authenticating a connection with a token carrying different roles or custom claims now silently stops existing live queries (same-role/claim renewals keep them alive). Teams using IdPs that rotate claims on renewal (e.g., Clerk's `fva`) must re-subscribe or strip volatile claims.
    - **Expired sessions:** Once a session expires over HTTP or gRPC, the server returns `The session has expired` and accepts only session-renewal/management calls (`signin`, `refresh`).
    - **Embedded JS:** Background errors or timeouts (such as `queueMicrotask` callbacks) now fail the enclosing call instead of returning silently.
  - **Security updates (`4.1.5`, all editions, no separate SurrealDB advisory):**
    - Updates `wasmtime` (running **Surrealism** Wasm extensions) to `48.0.12` for `RUSTSEC-2026-0691`, `RUSTSEC-2026-0692`, and `RUSTSEC-2026-0693`.
    - Updates `rquickjs` (embedded JS, off by default) to `0.15.0` for `RUSTSEC-2026-0709`.

## 2. Architecture, Trade-Offs & Failure Modes

- **Community vs. Enterprise storage boundary:** SurrealDB 4 standardizes single-node/embedded storage on `SurrealKV` (replacing RocksDB and IndexedDB via a one-way migration), while multi-node object-storage-backed clustering (**SurrealDS**) and SCIM 2.0 provisioning sit behind SurrealDB Enterprise / Cloud ([SurrealDB 4 GA blog](https://surrealdb.com/blog/surrealdb-4-the-database-and-memory-for-every-agent), [Changelog](https://surrealdb.com/changelog)). Meanwhile, **SurrealDB Earth** runs serverless per-agent/per-user isolated instances on Cloudflare.
- **Failover & compaction maturity (SurrealDS):** The rapid five-patch cadence in 15 days (`4.1.0` Dec 8 → `4.1.5` Dec 23) centered heavily on SurrealDS consensus failover, local log-gap recovery from object storage, backup completeness validation, and runaway vector/FTS compaction writes. Any self-hosted or managed SurrealDS evaluation must treat `4.1.5` as the minimum viable floor.
- **Silent live-query termination on claim churn:** Because `4.1.5` stops live queries without sending a disconnect/close frame when token roles or custom claims change, clients that renew JWTs with rotating claims can silently lose real-time updates unless they explicitly diff claims and re-issue `LIVE SELECT`.
- **Wasmtime dependency coupling:** Surrealism Wasm extensions inherit Wasmtime's security surface (`RUSTSEC-2026-0691`–`0693`), reinforcing the need to track SurrealDB patch releases closely whenever untrusted or semi-trusted Wasm extensions are enabled.

## 3. Concrete Relevance to `developing-today/code` (`atlas`, `fleet`, `launchpad`, `id`)

1. **`atlas` graph + vector evaluation:** `4.1.0`'s cheapest-route traversals, 1-bit vector quantization, and `4.1.1`'s runtime-value permission index scans directly address prior multi-tenant graph/vector cost and AuthZ pushdown gaps — worth benchmarking against Spanner Graph and LadybugDB/Oxigraph on `atlas` topologies.
2. **`id` / `launchpad` AuthZ & live queries:** If `id` or `launchpad` uses SurrealDB live queries with short-lived OIDC/JWT renewals, audit token claim stability (e.g., `fva`-style rotating claims) and implement client-side live-query re-subscription on `signin`/`refresh`.
3. **Cloudflare edge comparison (`SurrealDB Earth`):** SurrealDB Earth's one-isolated-DB-per-agent model on Cloudflare provides a direct architectural comparison point alongside Cloudflare Durable Objects SQLite and Turso for `launchpad` agent state.
4. **Wasmtime patch floor:** Any `atlas` or `fleet` sandbox running Surrealism Wasm extensions should enforce `>= 4.1.5` (`wasmtime 48.0.12`).

## 4. Related Research Catalog Notes

- [surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md](surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md)
- [surrealdb-33-inline-graph-adjacency-iso-gql-stateless-mcp-and-security-advisories-2026.md](surrealdb-33-inline-graph-adjacency-iso-gql-stateless-mcp-and-security-advisories-2026.md)
- [surrealdb-334-tenant-isolation-and-inline-graph-eval-for-atlas-starter.md](surrealdb-334-tenant-isolation-and-inline-graph-eval-for-atlas-starter.md)
- [surrealkv-and-surrealism-wasm-extension-audit-for-atlas.md](surrealkv-and-surrealism-wasm-extension-audit-for-atlas.md)
- [cloudflare-durable-objects-dec-2026-sqlite-cold-storage-export-30d-pitr-and-container-root-capability-caveats-for-launchpad-and-fleet-2026.md](cloudflare-durable-objects-dec-2026-sqlite-cold-storage-export-30d-pitr-and-container-root-capability-caveats-for-launchpad-and-fleet-2026.md)
