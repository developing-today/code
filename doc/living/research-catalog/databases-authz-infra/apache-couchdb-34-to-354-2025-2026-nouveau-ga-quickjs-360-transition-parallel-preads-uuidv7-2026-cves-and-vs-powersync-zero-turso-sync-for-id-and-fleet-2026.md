# Apache CouchDB 3.4 to 3.5.4 (2025–Dec 2026): Nouveau Lucene 10 GA, QuickJS 3.6.0 Default Transition, Parallel Preads (`couch_cfile`), UUIDv7, 2026 CVE Waves, and vs. PowerSync, Zero, and Turso Sync for `id` and `fleet`

- **Catalog Lane**: `databases-authz-infra` (Research Library Lane 4)
- **Last Verified**: `2026-12-30`
- **Primary Upstream**: [Apache CouchDB 3.5.x Release Notes](https://docs.couchdb.org/en/stable/whatsnew/3.5.html) | [Apache CouchDB 3.4.x Release Notes](https://docs.couchdb.org/en/stable/whatsnew/3.4.html) | [Apache CouchDB Release Blog](https://blog.couchdb.org/category/release/) | [ASF CouchDB Board Minutes](https://www.apache.org/foundation/board/minutes/CouchDB.html)
- **License**: Apache-2.0 (The Apache Software Foundation)
- **Linked Issue**: `Refs #20785`

---

## 1. Executive Summary & Architectural Thesis

Between late 2024 and December 2026, **Apache CouchDB** (`3.4.0` through `3.5.4`, released `2026-12-08`) executed its most consequential storage, runtime, and security modernization in the `3.x` lineage while preserving its Apache-2.0 license, HTTP/JSON multi-master **Couch Replication Protocol**, and cluster-level operational continuity ([3.5.x Release Notes](https://docs.couchdb.org/en/stable/whatsnew/3.5.html), [3.5.4 Announcement](https://blog.couchdb.org/2026/12/08/3-5-4/)).

Five verified shifts define the `3.4`–`3.5.4` era:

1. **Storage concurrency breakthrough (`couch_cfile` parallel preads in `3.5.0`)**: CouchDB replaced single-Erlang-process file-descriptor serialization with `dup()`-backed parallel `pread` calls (`[couchdb] use_cfile = true`, Linux/Unix only, not Windows) plus `fdatasync` commit savings, reporting 15%–40% higher throughput under concurrent read/write workloads and 30% higher random-read throughput across 2,000 concurrent clients on a 12-node cluster in upstream preliminary benchmarks ([3.5.0 Highlights](https://docs.couchdb.org/en/stable/whatsnew/3.5.html)).
2. **Nouveau Lucene 10 search reaches GA (`3.5.4`)**: Introduced as beta in `3.4.0`, upgraded to Lucene `10.4.0` with bulk index updates in `3.5.2` and Lucene `10.5.2` + Dropwizard `5.0.2` + default connection keepalive in `3.5.4`, **Nouveau** is no longer marked experimental (`#6171`), giving CouchDB a modern HTTP/2 + JVM Lucene 10 full-text and faceted search engine without legacy Clouseau/Erlang-node coupling ([3.5.4 Features](https://docs.couchdb.org/en/stable/whatsnew/3.5.html)).
3. **SpiderMonkey-to-QuickJS runtime transition (`3.4.0` -> `3.5.4` -> `3.6.0` default)**: CouchDB embedded **QuickJS** (~6 C files vs. 700+ C++ files for SpiderMonkey 91), reporting ~4x–5x faster view execution and 6x lower per-`couchjs` memory (~5 MB vs. ~30 MB) in upstream preliminary tests, upgraded QuickJS to NaN-boxed 64-bit values in `3.5.4` (`#6246`), shipped QuickJS-only binaries on RHEL 10 / AlmaLinux 10 starting in `3.5.1`, and formally announced that **CouchDB `3.6.0` will make QuickJS the default JavaScript engine** alongside a Background Scanner to flag SpiderMonkey/QuickJS incompatibilities prior to cutover ([3.5.1 Announcement](https://blog.couchdb.org/2025/11/), [3.4.0 Highlights](https://docs.couchdb.org/en/stable/whatsnew/3.4.html)).
4. **Protocol, crypto, and encoding hardening (`3.5.0`–`3.5.4`)**: Enabled `xxHash` (`0.8.4` in `3.5.4`) file checksums and PBKDF2-SHA256 `upgrade_hash_on_auth` by default in `3.5.0`, added native **UUIDv7** `_id` generation (`#5697`) in `3.5.1`, bumped minimum Erlang/OTP to **27** in `3.5.3`, added `_changes` `heartbeat_seq=true` (`#6165`) and `Jiffy 2.1.0` / `snappy 1.3.1` (up to 4x faster small-object JSON and 3x faster small-term snappy) in `3.5.4`.
5. **Two major Q4 2026 CVE waves (`3.5.3` and `3.5.4`)**: CouchDB `3.5.3` (`2026-10-12`) patched 6 CVEs including authenticated-admin OS command injection (`CVE-2026-86471`), prefixed `_users`/`_replicator` auth bypass (`CVE-2026-90800`), `_replicator` credential disclosure (`CVE-2026-107755`), and unbounded gzip DoS (`CVE-2026-90797`). CouchDB `3.5.4` (`2026-12-08`) patched 9 additional CVEs (`CVE-2026-121605` through `CVE-2026-147205`, with full advisory prose embargoed/delayed at release time) while locking down `POST /_replicate` to admin credentials (`#6249`), disabling `_rewrite` by default (`#6227`), and restricting `_users` `new_edits=false` writes to admins (`#6229`).

For **`developing-today/code`** (`id`, `fleet`, `launchpad`): CouchDB `3.5.4` remains a uniquely mature, license-clean, multi-master HTTP/JSON sync server for coarse-grained document/attachment replication and self-hosted "cloudless" topologies—**not** a replacement for SQLite-first local-first relational sync (`Turso Sync`, `PowerSync`, `Zero`, `Evolu`) or FoundationDB/PostgreSQL transactional cores, and **not** suitable for fine-grained collaborative CRDT editing without an application-level merge layer.

---

## 2. Verified Release Timeline (`3.4.0` through `3.5.4`, 2024–Dec 2026)

| Version | Release Date | Min Erlang/OTP | Headline Changes (Verified from Upstream Docs & Blog) |
| :--- | :--- | :--- | :--- |
| **3.4.0 / 3.4.1** | Late 2024 | OTP 25 | Nouveau (beta) Lucene search (`#4291`); QuickJS optional JS engine (`#4627`); xxHash checksums (`#4570`); PBKDF2-SHA256 (`#4814`, 600k iters + cache); Mango covering indexes (`#4512`); JWT `exp` required by default (`#5046`); Couch Scanner (`#5014`). `3.4.1` disabled `upgrade_hash_on_auth` by default to preserve downgrade safety from `3.4.x` to `3.3.x`. |
| **3.4.3** | `2025-03-18` | OTP 25 | Fixed attachment size calculation (`#5347`) and `atts_since` GET bug (`#5437`); runtime JS engine switching (`#5327`); SpiderMonkey 102/115/128 support; documented SM 1.8.5 vs. newer SM vs. QuickJS incompatibilities. |
| **3.5.0** | `2025-05-06` | OTP 25 (bins on OTP 26) | **Parallel preads (`couch_cfile`)** enabled by default (`#5399`); `fdatasync` commit optimization (`#5398`); `upgrade_hash_on_auth` + `xxHash` enabled by default (`#5526`, `#5517` — downgrade safe to `3.4.x` only); built-in reducers `_top_N`, `_bottom_N`, `_first`, `_last`; `couch_scanner_plugin_conflict_finder` (`#5466`); QuickJS BigInt + rope strings; Erlang 28 compat. |
| **3.5.1** | `2025-11-11` | **OTP 26** | Native **UUIDv7** `_id` algorithm (`#5697`, opt-in; sequential remains default); BTree engine term cache (`#5625`); HTTP/2 for Nouveau (`#5598`); ~30% faster bulk purge (`#5713`); 50–90% faster revid parsing (`#5701`); process limit bumped to 1M (`#5545`); RHEL 10 / AlmaLinux 10 binaries QuickJS-only; formal notice that **`3.6.0` switches default JS engine to QuickJS**. |
| **3.5.2 / 3.5.2.1** | May 2026 | OTP 26 | **Nouveau Lucene 10.4.0** (`#5628`, `#5940`) with Lucene 9 backward read + `nouveau_index_upgrader` scanner; Nouveau bulk index updates (`#5896`); SpiderMonkey 128 default (`#5624`); safe secret rotation (`#5754`); Jiffy 2.0 (`#5982`); view queue 100 KB -> 10 MB (`#5987`); QuickJS UAF/leak/Unicode 17/FP16 fixes. `3.5.2.1` refreshed convenience binaries for OTP 26 security fixes. |
| **3.5.3** | `2026-10-12` | **OTP 27** | **6 CVEs patched** (`CVE-2026-86471`, `CVE-2026-90797`, `CVE-2026-90798`, `CVE-2026-90799`, `CVE-2026-90800`, `CVE-2026-107755`); removed quadratic scan in `_bulk_docs` (`#6077`); QuickJS small-block allocator (10–40% microbenchmark gain, `#6018`); BTree term cache extended to view files (`#5883`); `hibernate_after` idle timeouts (`#5890`); 2–3x faster `_changes` sequence decoding (`#6115`); `_search_cleanup`/`_nouveau_cleanup` admin-only (`#6147`); credential stripping from shared `_replicator` (`#6157`). |
| **3.5.4** | `2026-12-08` | **OTP 27** | **9 CVEs patched** (`CVE-2026-121605`, `141361`, `147182`, `147194`–`147198`, `147205`); **Nouveau GA** (no longer experimental, `#6171`), Lucene `10.5.2` (`#6160`), Dropwizard `5.0.2` (`#6219`), keepalive by default (`#6189`); `POST /_replicate` requires admin (`#6249`); `_rewrite` disabled by default (`#6227`); `max_http_request_size` 4 GB -> 2 GB (`#6221`); `heartbeat_seq=true` for filtered `_changes` (`#6165`); `validate_eof` on `couch_file` (`#6114`); Jiffy `2.1.0` (up to 4x small JSON), snappy `1.3.1` (3x small terms), 1.4x internal repl, 2x shard splitting; QuickJS NaN-boxing (`#6246`). |

---

## 3. Deep Technical Breakdown

### 3.1 Storage Engine: `couch_cfile` Parallel Preads, EOF Validation & BTree Caching

Historically, CouchDB's append-only B-tree storage engine (`couch_bt_engine`) achieved MVCC lock-free reads at the database layer, **but** funneled every disk `pread`, `write`, and `fsync` for a shard through a single Erlang `couch_file` process owning the OS file descriptor. On high-core nodes or network block storage (such as LINSTOR/DRBD or cloud PD/EBS volumes), write/fsync latency stalled the `couch_file` mailbox and starved concurrent readers.

- **`couch_cfile` (`3.5.0`, `#5399`)**: Re-implements parts of Erlang's `file` module in C using `dup()`-cloned file descriptors so concurrent `pread` calls execute in parallel without blocking behind pending writes or `fdatasync` (`#5398`) commits. Writes remain serialized at the DB engine layer.
  - *Vendor-reported preliminary benchmarks (`3.5.0` release notes)*: +15% random doc reads, +15% `_all_docs`, +25% `_all_docs?include_docs=true`, +4% `_changes`, +8% single-doc writes, +30% random reads at 2,000 concurrent clients on a 12-node cluster, and +40% under simultaneous constant writes + concurrent reads on a single shard.
  - *Platform caveats*: Unavailable on **Windows** (`3.5.0`) and **32-bit systems** (`3.5.1`, `#5533`). Can be disabled via `[couchdb] use_cfile = false`.
- **Integrity & crash safety (`3.5.3`–`3.5.4`)**: `3.5.3` added explicit `fsync` after header reset/truncation (`#6025`) and bounded `couch_server` sharding (`[couchdb] max_couch_server_shards`, `#6022`) so high-core hosts do not fragment `max_dbs_open` into tiny per-shard quotas. `3.5.4` enabled `[couchdb] validate_eof = true` (`#6114`), checking that `couch_file`'s tracked EOF matches actual OS file length before writing a new B-tree header.
- **BTree term cache (`3.5.1`–`3.5.3`)**: Added for DB files in `3.5.1` (`#5625`) and extended to MapReduce view files in `3.5.3` (`#5883`, `[bt_engine_cache] view_btree_cache_depth`).

### 3.2 Nouveau Full-Text & Faceted Search Graduation (Lucene 10.5.2 GA)

Legacy CouchDB full-text search depended on **Clouseau** (a Scala/Java service communicating over Erlang distributed RPC and pinned to legacy Lucene versions). **Nouveau** replaces that bridge with a modern Java/Dropwizard HTTP/2 service talking directly to CouchDB:

- **Maturity trajectory**: Beta in `3.4.0` (Lucene 9.x) -> HTTP/2 transport + automatic index cleanup in `3.5.1` -> Lucene `10.4.0` + bulk index updates + `nouveau_index_upgrader` background migration scanner in `3.5.2` -> explicit TLS peer verification (`[nouveau] ssl_verify`) and admin-only `_nouveau_cleanup` in `3.5.3` -> **GA (`#6171`)**, Lucene `10.5.2`, Dropwizard `5.0.2`, default connection keepalive (`[nouveau] keepalive_msec`), and `update=true` freshness-bounded blocking (`#6235`) in `3.5.4`.
- **Operational note**: Nouveau still requires a JVM sidecar/service alongside Erlang CouchDB, and `3.5.4` (`#6219`) moved index names from URL path segments to query parameters (with backward detection for older Nouveau servers during rolling upgrades).

### 3.3 QuickJS Runtime & the `3.6.0` Default Cutover

Maintaining **SpiderMonkey** (Firefox's C++ JS engine) across Linux distros created severe packaging strain—especially on RHEL 9/10 and AlmaLinux 10 where distro SpiderMonkey packages lagged or disappeared.

- **Architecture**: CouchDB bundles **QuickJS** (~6 C files vs. 700+ C++ files for SpiderMonkey 91) directly in-tree. Upstream `3.4.0` preliminary measurements reported 4x faster execution than SpiderMonkey 1.8.5, 5x faster than SpiderMonkey 91, and 6x lower memory per `couchjs` worker (~5 MB vs. ~30 MB).
- **2026 maturation**: `3.5.2` fixed QuickJS regex/worker use-after-free bugs and added Unicode 17 + FP16; `3.5.3` added a custom small-block allocator (10–40% faster in microbenchmarks, `#6018`); `3.5.4` switched QuickJS values to 64-bit **NaN-boxing** (`#6246`, down from 16-byte structs).
- **Upgrade discipline**: `3.5.1` announced that **`3.6.0` will make QuickJS the default JS engine** (RHEL 10 / AlmaLinux 10 binaries are already QuickJS-only). Operators with legacy MapReduce design docs (especially SpiderMonkey 1.8.5 E4X/non-standard idioms) must run the `couch_scanner` QuickJS compatibility plugin before upgrading to `3.6.0`.

### 3.4 Replication Protocol, Revision Trees & Client Ecosystem Status

- **Filtered `_changes` checkpointing (`3.5.4`, `#6165`)**: Adding `heartbeat_seq=true` lets heartbeats carry the current update sequence so clients with highly selective filters advance checkpoints without re-scanning old sequences after reconnects; CouchDB's built-in replicator uses it automatically when supported.
- **Revision-tree stemming hardening (`3.5.4`, `#6174`, `#6179`, `#6195`, `#6203`)**: Removed `stem_interactive_updates` so interactive updates always stem revision trees, deduplicated branches before stemming, and fixed revision-path divergence when targets have different `revs_limit` values or VDU functions.
- **PouchDB & Nano ecosystem check (`2025–2026`)**:
  - **PouchDB** entered the **Apache Incubator** on `2025-04-15`, but as of the ASF Board minutes (`2026-05-20`) and npm registry checks (`2026-12`), its latest npm release remains **`9.0.0` (`2024-06-21`)** with no ASF Incubator release yet ([ASF Board Minutes 2026-05-20](https://www.apache.org/foundation/board/minutes/2026/board_minutes_2026_05_20.html), [selfstore PouchDB comparison](https://selfstore.dev/compare/pouchdb)). Teams building new browser/mobile clients against CouchDB must account for PouchDB's slow release cadence versus active alternatives (e.g., RxDB `17.x`, custom HTTP `_changes`/`_bulk_docs` sync clients, or SQLite-first sync engines).
  - **Nano** (CouchDB's official Node.js client) reported plans in the `2026-09-16` ASF Board report to ship a zero-dependency major release for supply-chain hardening ([ASF CouchDB Board History](https://www.apache.org/foundation/board/minutes/CouchDB.html)).
- **CouchDB 4.0 (FoundationDB backend) status**: Despite years of FoundationDB-backed `4.0` prototyping on `main`, ASF Board minutes through September 2026 show **no announced `4.0` release date**; active Sovereign Tech Agency-supported engineering and all production releases (`3.5.x` and upcoming `3.6.0`) remain on the `3.x` Erlang/B-tree architecture (see also [FoundationDB 7.3 to 8.0](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)).

---

## 4. Security Posture: Q4 2026 CVE Waves (`3.5.3` & `3.5.4`)

Operators running any CouchDB `<= 3.5.3` must treat **`3.5.4`** as a mandatory baseline:

| Release | Date | CVE IDs | Verified Impact & Hardening Details |
| :--- | :--- | :--- | :--- |
| **`3.5.3`** | `2026-10-12` | `CVE-2026-86471`, `CVE-2026-90797`, `CVE-2026-90798`, `CVE-2026-90799`, `CVE-2026-90800`, `CVE-2026-107755` | **`CVE-2026-86471`**: Authenticated server admin OS command injection (CWE-78) via unvalidated runtime config -> RCE as `couchdb` OS user ([SentinelOne](https://www.sentinelone.com/vulnerability-database/cve-2026-86471/)). **`CVE-2026-90800`** (High): Auth bypass on prefixed system DBs (`/foo/_users`, `/bar/_replicator`) allowing non-admin `_all_docs`/`_changes` reads ([CouchDB Advisory](https://docs.couchdb.org/en/stable/cve/2026-90800.html)). **`CVE-2026-107755`**: Non-owner authenticated users could read other users' replication credentials in shared `_replicator` via object-form URLs ([CVE.org](https://www.cve.org/CVERecord?id=CVE-2026-107755)). **`CVE-2026-90797`** (and `90798`/`90799`): Unbounded gzip decompression DoS in `chttpd` causing OOM ([NVD](https://nvd.nist.gov/vuln/detail/CVE-2026-90797)). |
| **`3.5.4`** | `2026-12-08` | `CVE-2026-121605`, `CVE-2026-141361`, `CVE-2026-147182`, `CVE-2026-147194`, `CVE-2026-147195`, `CVE-2026-147196`, `CVE-2026-147197`, `CVE-2026-147198`, `CVE-2026-147205` | 9 CVEs patched (full CVE narrative details delayed by CouchDB PMC past the initial 7-day window as of `2026-12-08`). Corresponding `3.5.4` code hardening includes: `POST /_replicate` requires admin (`#6249`) and full URLs (`#6190`); `_rewrite` disabled by default (`#6227`); `_users` `new_edits=false` admin-only (`#6229`); `max_http_request_size` halved to 2 GB (`#6221`); `Proxy-Authorization` stripped from ddoc functions (`#6254`); `Cache-Control` no-store on `_session` (`#6212`); redirect validation (`#6186`–`#6188`); `[jwt_keys]` and `[nouveau] ssl_password` scrubbed from logs (`#6237`). |

**Hardening takeaway**: Never expose CouchDB's `/_node/*/_config/*` or `_replicate` directly to untrusted networks; always front CouchDB with an authenticating reverse proxy (or Cloudflare Access / Envoy Gateway), enforce `3.5.4+`, and enable JWT `exp` + `nbf` claims.

---

## 5. Comparison vs. Modern Sync & Document Alternatives (2026)

| Dimension | **Apache CouchDB `3.5.4`** | **PowerSync (2025–2026)** | **Rocicorp Zero `v1.0`** | **Turso Sync (2026)** | **FerretDB v2 / DocumentDB** |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **License** | **Apache-2.0** | Apache-2.0 (self-host) / commercial cloud | Apache-2.0 (core) | MIT / Apache-2.0 | Apache-2.0 / MIT (`pg_documentdb`) |
| **Data Model** | JSON documents + binary attachments + MVCC rev trees | Client SQLite + server Postgres/Mongo/MySQL | Client SQLite/IDB + server Postgres (ZQL) | Embedded SQLite / Turso DB | BSON documents on PostgreSQL |
| **Topology / Sync** | True peer/multi-master HTTP Couch Replication Protocol | Hub-and-spoke SQLite Sync Streams | Hub-and-spoke `zero-cache` + server-authoritative mutators | Push/pull logical CDC + partial sync | Primary/replica Postgres (no offline multi-master) |
| **Conflict Model** | Deterministic rev-tree winner + app-resolved `_conflicts` | Server-side custom write/upload handlers | Server-authoritative mutator rebase | Last-push-wins (row/page) | ACID serializable/MVCC on Postgres |
| **Full-Text / Search** | **Nouveau (Lucene 10.5.2, GA)** + Mango covering indexes | SQLite FTS5 local + Postgres server | Postgres server + ZQL client | SQLite FTS5 local | Postgres GIN + HNSW vector |
| **Runtime Footprint** | Erlang/OTP 27 + QuickJS (optional JVM for Nouveau) | Rust/Elixir/Node sync service + Postgres | Node/TS `zero-cache` + Postgres | Rust single binary / libSQL | Go proxy + PostgreSQL |
| **Best Fit** | Self-hosted cloudless multi-master doc/attachment sync (e.g., Obsidian LiveSync, field-edge replication) | Offline-first relational apps backed by Postgres | Ultra-low-latency reactive web apps over Postgres | Embedded edge SQLite replicas with partial sync | MongoDB wire-compat on CloudNativePG |

Cross-references in this catalog:
- [PowerSync 2025–2026 SQLite-First Sync Streams](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)
- [Rocicorp Zero v1.0 & ZQL](./rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md)
- [Turso Sync 2026 Logical CDC & Partial Sync](./turso-sync-2026-logical-cdc-push-pull-partial-sync-last-push-wins-cve-2026-85698-and-vs-embedded-replicas-powersync-zero-and-evolu-for-id-launchpad-and-fleet-2026.md)
- [Evolu vs. Triplit E2EE Local-First SQLite](./evolu-vs-triplit-post-quantum-symmetric-e2ee-relays-range-reconciliation-and-local-first-sqlite-2026.md)
- [PGlite 0.4–0.5.15 WASM PostgreSQL](./pglite-04-to-0515-2026-wasm-postgresql-186-pgvector-postgis-opfs-databricks-stewardship-and-vs-sqlite-turso-powersync-and-zero-for-id-and-launchpad-2026.md)
- [FerretDB v2 & Linux Foundation DocumentDB](./ferretdb-v2-and-linux-foundation-documentdb-2025-2026-pg-documentdb-bson-hnsw-postgres-mongodb-compat-and-vs-firestore-enterprise-cloudnativepg-for-fleet-2026.md)

---

## 6. Architectural Implications & Actionable Ideas for `developing-today/code`

1. **Do not adopt CouchDB as a primary relational or AuthZ store for `id`, `fleet`, or `launchpad`**:
   - For relational offline-first apps on `id`/`launchpad`, SQLite-first sync (`Turso Sync`, `PowerSync`, or `Evolu` for E2EE) avoids CouchDB's per-document `_conflicts` revision-tree bloat and PouchDB's stagnant `9.0.0` release cadence.
   - For multi-tenant document workloads on `fleet` Kubernetes/Talos clusters, `FerretDB v2` on `CloudNativePG` keeps backups, PITR, and observability unified on PostgreSQL.
2. **Where CouchDB `3.5.4` *does* earn a slot (Homelab / `fleet` self-hosted cloudless sync)**:
   - **Personal/team offline-first knowledge & attachment sync** (e.g., Obsidian Self-hosted LiveSync, disconnected field-edge nodes syncing JSON + binary blobs over standard HTTP/TLS through Cloudflare Tunnel) where true peer-to-peer / multi-master HTTP replication and zero vendor lock-in matter more than SQL joins.
   - **Deployment baseline on Talos Kubernetes / LINSTOR**: Pin **`apache/couchdb:3.5.4`** (OTP 27), leave `[couchdb] use_cfile = true` enabled (critical for reducing reader starvation on network-backed LINSTOR/DRBD volumes), enable `[couchdb] js_engine = quickjs` early to eliminate SpiderMonkey memory overhead (~5 MB vs. ~30 MB per `couchjs` worker) and validate design docs ahead of `3.6.0`, enable UUIDv7 (`[uuids] algorithm = utc_id` or `uuid_v7` per `3.5.1` `#5697`) for time-ordered B-tree locality, and deploy **Nouveau** only if full-text/faceted search is genuinely required (otherwise omit the JVM sidecar).
3. **Mandatory security guardrails if deployed on `fleet`**:
   - Block `/_node/*/_config/*`, `/_replicate`, and prefixed `/*/_users` or `/*/_replicator` paths at the Gateway API / Cloudflare Access layer.
   - Enable `couch_scanner_plugin_conflict_finder` (`3.5.0`) on a low-priority schedule to catch silent replication conflict accumulation before B-tree bloat degrades compaction.

---

## 7. Verification & Primary Sources

- **Apache CouchDB `3.5.x` Official Release Notes (`3.5.0`–`3.5.4`)**: [https://docs.couchdb.org/en/stable/whatsnew/3.5.html](https://docs.couchdb.org/en/stable/whatsnew/3.5.html)
- **Apache CouchDB `3.4.x` Official Release Notes (`3.4.0`–`3.4.3`)**: [https://docs.couchdb.org/en/stable/whatsnew/3.4.html](https://docs.couchdb.org/en/stable/whatsnew/3.4.html)
- **Apache CouchDB `3.5.4` Release Announcement (`2026-12-08`)**: [https://blog.couchdb.org/2026/12/08/3-5-4/](https://blog.couchdb.org/2026/12/08/3-5-4/)
- **Apache CouchDB `3.5.3` Release Announcement (`2026-10-12`)**: [https://blog.couchdb.org/2026/10/12/3-5-3/](https://blog.couchdb.org/2026/10/12/3-5-3/)
- **Apache CouchDB `3.5.1` Release Announcement & `3.6.0` QuickJS Notice (`2025-11-11`)**: [https://blog.couchdb.org/2025/11/](https://blog.couchdb.org/2025/11/)
- **Apache CouchDB CVE-2026-90800 Official Advisory**: [https://docs.couchdb.org/en/stable/cve/2026-90800.html](https://docs.couchdb.org/en/stable/cve/2026-90800.html)
- **NVD CVE-2026-90797 (Unbounded Gzip DoS)**: [https://nvd.nist.gov/vuln/detail/CVE-2026-90797](https://nvd.nist.gov/vuln/detail/CVE-2026-90797)
- **CVE.org CVE-2026-107755 (`_replicator` Credential Disclosure)**: [https://www.cve.org/CVERecord?id=CVE-2026-107755](https://www.cve.org/CVERecord?id=CVE-2026-107755)
- **SentinelOne CVE-2026-86471 (Admin Config RCE)**: [https://www.sentinelone.com/vulnerability-database/cve-2026-86471/](https://www.sentinelone.com/vulnerability-database/cve-2026-86471/)
- **ASF CouchDB Board Minutes History (`2025–2026`)**: [https://www.apache.org/foundation/board/minutes/CouchDB.html](https://www.apache.org/foundation/board/minutes/CouchDB.html)
- **ASF Board Minutes (`2026-05-20`, PouchDB Incubator Status)**: [https://www.apache.org/foundation/board/minutes/2026/board_minutes_2026_05_20.html](https://www.apache.org/foundation/board/minutes/2026/board_minutes_2026_05_20.html)
- **2025–2026 Apache CouchDB User Survey Results**: [https://blog.couchdb.org/category/news/](https://blog.couchdb.org/category/news/)
