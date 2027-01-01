# `ZeBridge` Bidirectional Local-First PostgreSQL Over NATS and Zig NATS Clients (`nats-io/nats.zig` `v0.1.0` vs. `lalinsky/nats.zig`)

**Date:** 2027-01-01
**Lane:** Research Library Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
**Refs:** #20785
**Batch:** `research-library-lane2-b233-v1`
**Status:** Producer-complete, statically audited (`compiled_by_producer: false`)

## Scope & Context

This entry resolves two cross-lane items queued during Lane 3 runs (`b222`, `b223`):

1. **`ndrean/ZeBridge`:** Bidirectional local-first PostgreSQL replicas synchronized over NATS, built in Zig with a `libzbcore.so` C ABI and multi-platform client wrappers.
2. **Zig NATS Client Ecosystem:** Compares official **`nats-io/nats.zig` (`v0.1.0`, Apache-2.0)** against community **`lalinsky/nats.zig`** (`zio` coroutine runtime).

Both fit squarely alongside our existing [NATS Server `2.15.4` PQ audit](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md), [PowerSync `0.5.4` analysis](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md), and [Zero `1.0` / ElectricSQL `1.6.4` comparison](./zero-10-and-electricsql-164-2026-postgres-sync-databricks-cloud-shutdown-and-crdt-boundary-for-id-and-super-2026.md).

## 1. `ndrean/ZeBridge` — Authoritative Postgres Sync Over NATS

Sources: [GitHub `ndrean/ZeBridge`](https://github.com/ndrean/ZeBridge), [`DEPLOYMENT.md`](https://github.com/ndrean/ZeBridge/blob/main/DEPLOYMENT.md), and the author's Nov 7, 2026 [Hacker News discussion](https://news.ycombinator.com/item?id=50354763).

### Architecture & Non-CRDT Contract (Verified Facts)

- **Target Workload:** Explicitly designed for **B2B multi-tenant operational apps** (fleets, depots, field teams) where each customer organization is a tenant column sharing a working dataset. Explicitly **not** aimed at consumer B2C single-user-per-tenant apps.
- **Data Plane:** Replicates Postgres-enabled table schemas (`zebridge_enable(..., writable => true)`) down to local **SQLite, PGlite, or DuckDB** replicas on devices, seeds from generation snapshots (`GENERATIONS_ENABLED=1`), and handles Postgres-supported migrations. NATS carries messages and also reaches application backend services over the same connection.
- **Authoritative Write Verdict Model (vs. CRDTs):** Offline writes are applied locally immediately, durably queued in a local outbox, and replayed on reconnect to PostgreSQL. PostgreSQL remains the **sole authority** (running functions, foreign keys, and row-level security). Every write terminates in an explicit verdict: **accepted**, or **refused with reason and rolled back locally**.
- **Parallel Write Lanes & Causal Ordering (`>= 0.3.0`):** The bridge applies writes across up to **8 parallel lanes** (each with its own Postgres connection). To prevent FK violations when sequential writes race across lanes, clients enforce per-device causal ordering by default (each write waits for the previous unsettled write's verdict). Callers can override with `after` (pointing to a specific predecessor ID from `mutateWithId()`) or `independent` (for non-dependent writes like page views).
- **Auth & Enrollment:** ZeBridge delegates authentication entirely to the app backend (OAuth, magic links, passwords, any language). Once authenticated, the backend asks Postgres for a **one-time invite code** scoped to principal + tenant via a minimal invite-only DB role — no custom write API or sync endpoint is required.
- **Deployment & Security:** Requires Postgres with `wal_level = logical` (plus dedicated `BRIDGE_CDC_PUBLICATION` and `BRIDGE_CDC_SLOT`, `DATABASE_READER_URL`, `DATABASE_WRITER_URL`), `nats-server`, and the Zig-built `bridge` / `bridge_sweeper` binaries (`zig build -Doptimize=ReleaseFast`). `bridge --init-nats operator --dir /etc/zebridge` generates operator-mode NATS configs (`nats-server.conf`, `.env.nats`, `creds/bridge.creds`, `operator.store`). Supports `tls://` and `wss://` with system root CAs on desktop and a bundled Mozilla CA bundle on iOS/Android in `libzb` (custom CA via `caFile` / `NODE_EXTRA_CA_CERTS`).
- **Cross-Platform Clients:** TypeScript (browser & Node) plus a **native Zig library (`libzbcore.so`) with a C ABI**, wrapped for Swift, Android, React Native, Flutter, and Python.

### Design Trade-Offs & Comparison

| Dimension              | `ZeBridge`                                             | PowerSync                                              | ElectricSQL                                              | CRDTs (`Automerge` / `p2panda`)                  |
| ---------------------- | ------------------------------------------------------ | ------------------------------------------------------ | -------------------------------------------------------- | ------------------------------------------------ |
| **Authority Model**    | Central Postgres (explicit accept/rollback verdict)    | Client SQLite + upload queue; app writes backend logic | Distributes Postgres changes; write path is app-supplied | Decentralized convergence (no central rollback)  |
| **Transport**          | NATS (`tls://` / `wss://` + operator creds)            | Proprietary/managed or self-hosted sync service        | HTTP shapes / log                                        | `iroh` / QUIC / Willow / arbitrary carrier       |
| **Client Storage**     | SQLite, PGlite, DuckDB                                 | SQLite (OPFS / native)                                 | App-chosen                                               | Embedded CRDT store / SQLite                     |
| **Multi-Platform ABI** | Zig `libzbcore.so` C ABI + TS                          | Rust SQLite core + SDKs                                | TS/Elixir                                                | Rust/Wasm/UniFFI                                 |
| **Sweet Spot**         | B2B tenant datasets needing Postgres FK/RLS invariants | General offline-first mobile apps                      | Read-heavy Postgres fan-out                              | Offline collaborative docs & peer-to-peer graphs |

### Failure Modes & Operational Risks

- **Local Rollback UX:** Because writes are speculative until Postgres judges them, apps must gracefully surface and reconcile refused/rolled-back writes (unlike [Automerge `3.6`](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md) or [p2panda `0.8.3`](./p2panda-083-dec-2026-supervisor-actors-unified-core-rng-uniffi-gaps-and-reflection-v06-pre-10-gate-2026.md) CRDTs).
- **Logical Replication Slot Pressure:** Requires `max_replication_slots`, `max_wal_senders`, and `max_slot_wal_keep_size = 10GB` guardrails so a stalled bridge cannot exhaust Postgres WAL disk space.
- **No Built-In E2EE / Peer Sync:** Relies on NATS TLS + operator creds and central Postgres rather than peer-to-peer E2EE (`DCGKA`/Keyhive).

## 2. Zig NATS Clients: `nats-io/nats.zig` (`v0.1.0`) vs. `lalinsky/nats.zig`

Sources: [official `nats-io/nats.zig`](https://github.com/nats-io/nats.zig), [community `lalinsky/nats.zig`](https://github.com/lalinsky/nats.zig), and the [Ziggit NATS showcase thread](https://ziggit.dev/t/nats-client-library/11840).

| Feature / Property        | `nats-io/nats.zig` (`v0.1.0`)                                                                                                                        | `lalinsky/nats.zig`                                                                                                 |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| **Maintainer & License**  | Official `nats-io` org, Apache-2.0                                                                                                                   | Community (`lalinsky`, LLM-assisted disclosure)                                                                     |
| **I/O Architecture**      | `std.Io`-idiomatic public API; internal background I/O thread using direct `poll(2)` (requires `std.Io.Threaded`; `std.Io.Evented` blocked upstream) | Built on `std.Io` / updated Jan 25, 2026 to use author's `zio` coroutine runtime for single-threaded responsiveness |
| **Batching / Throughput** | Lock-free `>= 2 MB` power-of-2 ring buffer drained by `io_task` (vendor/README claim: `100K+ msgs/sec`)                                              | Idiomatic Zig port modeled on official Go/C NATS clients                                                            |
| **Feature Coverage**      | Core pub/sub, server-auth TLS, JetStream (pull + push), Key-Value Store, Micro Services API                                                          | Core pub/sub, callbacks, `request` / `requestMany`, JetStream streams & durable push consumers                      |
| **Known Gaps**            | Pre-1.0 API stability; **Object Store and mTLS not yet implemented**                                                                                 | Explicitly not production-ready; community-maintained                                                               |

- **Gotcha (`nats-io/nats.zig`):** Callback messages are freed automatically after the handler returns (no `msg.deinit()`), and calling `nextMsg()`/`tryNextMsg()` on a callback subscription asserts `mode == .manual` and traps. Always call `flush()` after `subscribeSync()` when separate publisher/subscriber clients need deterministic delivery.

## 3. Concrete Relevance to `developing-today` Projects

- **`Fleet` & `Super` Operational Sync:** `ZeBridge`'s model — Postgres RLS + FK invariants over NATS operator-mode creds with an **8-lane causally ordered write bridge** — is a strong fit for any future `Fleet` depot/worker control surface that already runs NATS and Postgres, without introducing a CRDT mismatch for transactional state.
- **`id` Collaborative Docs:** Do **not** replace `id`'s `p2panda` / Willow / `iroh` substrate with `ZeBridge` (centralized Postgres authority conflicts with peer-to-peer offline authorship and E2EE). Use `ZeBridge` only as an architectural contrast pattern for the outbox + explicit verdict model.
- **Zig / Roc Native Hosts:** For native Zig daemons or ROC Arcade edge helpers speaking NATS, standardize on official **`nats-io/nats.zig`** (`Apache-2.0`, lock-free ring buffer, KV + Micro Services), keeping track of the missing **mTLS** and **Object Store** gaps before deploying against post-quantum/mTLS [NATS `2.15.4`](./nats-215-4-dec-2026-adr62-desired-state-adr63-backups-and-pq-xwing-refresh-2026.md) clusters.

## 4. Newly Queued Follow-Ups

1. **`nats-io/nats.zig` mTLS & `std.Io.Evented` tracking:** Re-check when upstream Zig `std.Io.Evented` gains full network read/write support and `nats-io/nats.zig` adds mTLS + Object Store.
2. **`ZeBridge` `libzbcore.so` Android/Wasm footprint:** Measure binary size and battery/Doze reconnect behavior of `libzbcore.so` on Android vs. PowerSync Rust SQLite core (`0.5.4`).
3. **IETF `draft-bruynooghe-n0-quic-nat-traversal-01` (Dec 22, 2026):** Note fresh revision published on [IETF Datatracker](https://datatracker.ietf.org/doc/draft-bruynooghe-n0-quic-nat-traversal/) to diff against our [earlier draft-01 audit](./ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md).

## 5. Sources

- `ndrean/ZeBridge` repository: https://github.com/ndrean/ZeBridge
- `ZeBridge` `DEPLOYMENT.md`: https://github.com/ndrean/ZeBridge/blob/main/DEPLOYMENT.md
- `ZeBridge` Hacker News thread (Nov 7, 2026): https://news.ycombinator.com/item?id=50354763
- Official `nats-io/nats.zig` (`v0.1.0`, Apache-2.0): https://github.com/nats-io/nats.zig
- Community `lalinsky/nats.zig`: https://github.com/lalinsky/nats.zig
- Ziggit NATS client showcase thread (updated Jan 25, 2026): https://ziggit.dev/t/nats-client-library/11840
- IETF `draft-bruynooghe-n0-quic-nat-traversal-01` (Dec 22, 2026): https://datatracker.ietf.org/doc/draft-bruynooghe-n0-quic-nat-traversal/
- Cross-linked catalog entries:
  - [nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md)
  - [nats-215-4-dec-2026-adr62-desired-state-adr63-backups-and-pq-xwing-refresh-2026.md](./nats-215-4-dec-2026-adr62-desired-state-adr63-backups-and-pq-xwing-refresh-2026.md)
  - [powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md)
  - [zero-10-and-electricsql-164-2026-postgres-sync-databricks-cloud-shutdown-and-crdt-boundary-for-id-and-super-2026.md](./zero-10-and-electricsql-164-2026-postgres-sync-databricks-cloud-shutdown-and-crdt-boundary-for-id-and-super-2026.md)
  - [automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
  - [p2panda-083-dec-2026-supervisor-actors-unified-core-rng-uniffi-gaps-and-reflection-v06-pre-10-gate-2026.md](./p2panda-083-dec-2026-supervisor-actors-unified-core-rng-uniffi-gaps-and-reflection-v06-pre-10-gate-2026.md)
  - [ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md](./ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md)
