# Cloudflare Durable Objects Dec 2026 SQLite Cold-Storage Export (30-Day PITR Inspection) & Container API Root-Capability / `exec()` / Snapshot Caveats for `launchpad` & `fleet` (2026)

- **Lane**: `research-library-lane4` (Databases, AuthZ & Infra)
- **Batch**: `research-library-lane4-b141-v1`
- **Date**: 2026-12-28
- **Status**: Living Research Reference
- **Related Tracking**: `Refs #20785`

## 1. Executive Summary

Two late-December 2026 Cloudflare platform updates directly affect operational debugging, backup/forensics, and security boundaries for `developing-today/code` (`launchpad` and `fleet` workloads running on Durable Objects + Cloudflare Containers):

1. **Zero-Wake Durable Objects SQLite Cold-Storage Export (Dec 22, 2026)**: Cloudflare launched offline SQLite database export via `cf durable-objects export` (`cf` `v1.0.0`+, with `--bookmark`/`--timestamp` 30-day historical export in `cf` `v1.2.0`+) and the REST API (`GET /accounts/{account_id}/workers/durable_objects/namespaces/{namespace_id}/export`). Exports reconstruct a standalone `.sqlite` file from cold storage **without waking the Durable Object or executing application code**, eliminating custom debug endpoints while introducing non-obvious consistency, WAL-size (`64 MiB`), `storage.deleteAll()` replay, and account-wide concurrency limits ([Cloudflare Durable Objects Export Docs, Dec 22, 2026](https://developers.cloudflare.com/durable-objects/observability/export-database/); [Durable Objects Changelog, Dec 22, 2026](https://developers.cloudflare.com/changelog/post/2026-12-22-durable-objects-export/)).
2. **Durable Object Container API Security & Lifecycle Caveats (Dec 3–21, 2026)**: With `@cloudflare/containers` deprecated in favor of direct `this.ctx.container` calls, Cloudflare's December 21, 2026 API reference flags a critical security boundary difference: under the **`durable_object` scheduling policy**, the `user` setting **does not restrict processes** — every process retains full Linux `root` capabilities and can switch back to `root` (unlike the default scheduling policy). Additional sharp edges govern `exec()` child-process signaling, `output()` DO memory buffering, snapshot ID persistence, and December 1, 2026 Observability log billing ([Durable Object Container API Docs, Dec 21, 2026](https://developers.cloudflare.com/containers/api/durable-object-container/); [Migrate to Durable Object Container API, Dec 3, 2026](https://developers.cloudflare.com/containers/guides/migrate-to-durable-object-container-api/)).

## 2. Durable Objects SQLite Cold-Storage Export (Dec 22, 2026)

### 2.1 Mechanics: CLI (`cf`) vs. Direct REST API

- **Supported Scope**: Global, SQLite-backed Durable Objects only (including SQLite-backed DOs that also use the KV Storage API). Key-value-backed or colo-local Durable Object namespaces return **`HTTP 403`** ([Export a SQLite database for debugging](https://developers.cloudflare.com/durable-objects/observability/export-database/)).
- **CLI Flow (`cf durable-objects export`)**:
  - Targets objects by `--worker` + `--class` + `--name` (with optional `--jurisdiction eu|us|fedramp`), `--id` (64-char hex ID from `newUniqueId()`), or `--namespace-id`, plus `--output` and `--dry-run`.
  - Downloads a ZIP archive containing `main.sqlite` and `main.sqlite-wal` (plus `INCOMPLETE.txt` if log replay terminated early), then automatically folds the WAL into a single standalone `.sqlite` file using `PRAGMA journal_mode = DELETE`.
  - With `cf >= 1.2.0`, `--bookmark` or `--timestamp` exports the database as it existed at any point within the **past 30 days** without modifying or waking the live object (contrast with live Point-in-Time Recovery, which stages a restore bookmark and requires `ctx.abort()` on the live DO to roll back ([SQLite Storage API](https://developers.cloudflare.com/durable-objects/api/sqlite-storage-api/))).
- **Direct REST API**: `GET https://api.cloudflare.com/client/v4/accounts/{account_id}/workers/durable_objects/namespaces/{namespace_id}/export` accepts either `durable_object_id` or both `durable_object_name` + `jurisdiction` (unknown/repeated params return `HTTP 400`). Callers must keep `main.sqlite` and `main.sqlite-wal` together before opening or checkpointing with SQLite.
- **Audit & Access Control**: Requires at least **Editor** access to the owning Worker (matching [Data Studio](https://developers.cloudflare.com/durable-objects/observability/data-studio/)). Every export is recorded in Cloudflare account audit logs and includes internal Durable Object tables while excluding in-memory state.

### 2.2 Operational Limits, Failure Modes, & Consistency Caveats

| Limit / Failure Mode                    | Exact Verified Behavior (Dec 22, 2026)                                                                                                                                           | Operational Implication                                                                                                      |
| --------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| **Cold-Storage Lag**                    | Reconstructs from cold storage; recently acknowledged writes may be absent **even when `incomplete: false`**                                                                     | Never treat export as a linearizable snapshot for live financial/auth mutations; use the owning DO for live coordination     |
| **Partial Replay (`incomplete: true`)** | If log replay stops after base streaming begins, still writes a readable `.sqlite` file + `INCOMPLETE.txt` (`cf` emits `incomplete: true`)                                       | Automation scripts **must** inspect the structured `incomplete` flag rather than checking file existence alone               |
| **64 MiB Single-Tx WAL Cap**            | An uncommitted transaction whose WAL frames exceed **`64 MiB`** stops log replay at the previous commit and marks export incomplete                                              | Avoid bulk single-transaction SQLite migrations > 64 MiB inside a DO if offline forensic exports are needed                  |
| **`storage.deleteAll()` Reset Bug**     | Known limitation: log replay across a `storage.deleteAll()` followed by new writes can stop early, producing an incomplete export with **pre-reset state**                       | Prefer explicit `DELETE FROM` / schema-level resets over `storage.deleteAll()` on DOs requiring reliable cold-storage export |
| **Account-Wide Quotas**                 | Max **2 concurrent exports** (3rd rejected immediately, not queued); max **10 starts per rolling 60s** (`HTTP 429` + `Retry-After`); shared capacity can still return `HTTP 503` | Serialize export tooling (concurrency `<= 2`) and apply bounded exponential backoff with jitter on `503`                     |
| **Stream Idle Timeout**                 | Fails if client stalls reading or no data arrives for **60 seconds** (no fixed total transfer cap while streaming)                                                               | Stream exports directly to disk rather than buffering in memory                                                              |
| **Read-Only (No Import)**               | No file import/restore path; offline copy only                                                                                                                                   | Use DO PITR (`bookmark` + `ctx.abort()`) for actual state rollbacks                                                          |

## 3. Durable Object Container API Security & Lifecycle Caveats (Dec 3–21, 2026)

With `@cloudflare/containers` deprecated, Workers now extend `DurableObject` directly and control their attached Linux VM container through `this.ctx.container` without requiring a new Durable Object migration tag (keeping Worker name, class name, binding, and image unchanged) ([Migrate to Durable Object Container API](https://developers.cloudflare.com/containers/guides/migrate-to-durable-object-container-api/)).

Key verified engineering and security constraints from the December 2026 documentation:

1. **Critical Root-Capability Boundary (`durable_object` Scheduling Policy)**:
   - Under the **`durable_object` scheduling policy**, setting `user` **does not restrict a process** — every process runs with the same Linux capabilities as **`root`**, file permissions do not stop it, and it can switch back to `root` (the UID/GID only sets ownership on newly created files).
   - Under the **default scheduling policy**, non-root users have no capabilities and standard Linux file permissions apply ([Durable Object Container API, Dec 21, 2026](https://developers.cloudflare.com/containers/api/durable-object-container/)).
2. **Startup vs. Readiness Race**: `ctx.container.start()` returns immediately once options validate and sets `running = true` _before_ the container is ready for traffic. Callers must pair `monitor()` (to catch startup failures such as oversized `env`) with application health/port readiness checks via `getTcpPort(port)` — even `exec(["true"])` only proves command execution, not HTTP readiness.
3. **Process Tree & Memory OOM Traps in `exec()`**:
   - `kill()` and `signal()` only reach the direct process started by `exec()`, **not** grandchildren spawned by `bash -c`, yet `output()` waits until those child processes exit.
   - `output()` buffers all stdout/stderr inside the **Durable Object's own memory limit**; stream stdout and stderr concurrently and always `await exitCode` (a dropped connection ends streams cleanly without raising a stream error).
   - `enable_request_signal` only propagates client disconnects through `fetch()`, **not** through RPC methods.
4. **Snapshot Lifecycle & Billing**: The Worker API provides **no method to list, inspect, or delete snapshots** — applications must persist returned snapshot IDs in Durable Object SQLite storage or manage them via `cf`/API. Container logs use **Cloudflare Observability pricing** starting **December 1, 2026** (7-day retention, exportable via Logpush) ([Cloudflare Containers FAQ, Dec 3, 2026](https://developers.cloudflare.com/containers/faq/)).

## 4. Concrete Recommendations for `launchpad` & `fleet`

1. **Drop Custom Debug HTTP Endpoints on SQLite DOs in Favor of `cf durable-objects export`**: Use zero-wake cold-storage exports (`--bookmark`/`--timestamp`) for incident forensics and schema diffs on `launchpad` DOs, keeping production Workers free of ad-hoc admin dump routes. Enforce `incomplete === false` checks in any automated export script and respect the 2-concurrent / 10-per-60s account limits.
2. **Avoid `storage.deleteAll()` + >64 MiB Single Transactions on Forensic-Critical DOs**: Because both trigger incomplete cold-storage WAL replay as of Dec 22, 2026, chunk large backfills and use explicit table deletes when resetting DO state.
3. **Never Rely on Container `user` Isolation Under `durable_object` Scheduling**: Treat every `durable_object`-scheduled container as full-root inside its VM boundary; for multi-tenant untrusted code execution in `launchpad`/`fleet`, isolate per-tenant workloads across separate VM instances/DOs (or Wasm sandboxes) rather than OS user accounts inside one container.
4. **Track Container Snapshot IDs in DO SQLite & Bound `exec()` Streams**: Store every snapshot ID immediately in `this.ctx.storage.sql` so orphaned snapshots can be reaped via `cf`/API, and wrap `exec()` with concurrent stream readers + explicit `exitCode` checks instead of `output()`.

## 5. Related Catalog Entries

- [Cloudflare Durable Objects SQLite & R2 Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [Cloudflare Containers: `ctx.container`, Durable Object Scheduling, Snapshots, & Dec 2026 Legacy Sunset (2026)](./cloudflare-containers-ctx-container-durable-object-scheduling-snapshots-and-dec-2026-legacy-sunset-2026.md)
- [Cloudflare Containers Durable Object API, Sandboxes 1.0, & Workers VPC Mesh Networks for `fleet` & Homelab (2026)](./cloudflare-containers-durable-object-api-sandboxes-10-and-workers-vpc-mesh-networks-for-fleet-and-homelab-2026.md)
- [Cloudflare Dec 2026: `workerd` S3, Durable Objects Clustering, & Inbound UDP Workers (2026)](./cloudflare-dec-2026-workerd-s3-durable-objects-clustering-and-inbound-udp-workers-2026.md)
- [Cloudflare Workflows GA (2025–2026): Step Durability, `waitForEvent`, & Streamed Outputs vs. Temporal, Restate, & DBOS](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md)
- [DO SQLite & R2 Iceberg Tiering for `launchpad` & `fleet` (Starter)](./do-sqlite-and-r2-iceberg-tiering-for-launchpad-and-fleet-starter.md)

## 6. Primary Sources

- [Cloudflare Docs — Export a SQLite database for debugging (Dec 22, 2026)](https://developers.cloudflare.com/durable-objects/observability/export-database/)
- [Cloudflare Changelog — Export a Durable Objects SQLite database for debugging (Dec 22, 2026)](https://developers.cloudflare.com/changelog/post/2026-12-22-durable-objects-export/)
- [Cloudflare Docs — SQLite-backed Durable Object Storage API (Dec 22, 2026)](https://developers.cloudflare.com/durable-objects/api/sqlite-storage-api/)
- [Cloudflare Docs — Data Studio for Durable Objects](https://developers.cloudflare.com/durable-objects/observability/data-studio/)
- [Cloudflare Docs — Durable Object Container API (Dec 21, 2026)](https://developers.cloudflare.com/containers/api/durable-object-container/)
- [Cloudflare Docs — Migrate from the Container class to the Durable Object Container API (Dec 3, 2026)](https://developers.cloudflare.com/containers/guides/migrate-to-durable-object-container-api/)
- [Cloudflare Docs — Cloudflare Containers FAQ (Dec 3, 2026)](https://developers.cloudflare.com/containers/faq/)
