# CockroachDB v26.4 RLS/SAN Hardening & Custom RPC Canary Runbook

- **Slug**: `cockroachdb-264-rls-san-hardening-and-rpc-canary-starter`
- **Category**: Distributed SQL Operations & Security Hardening
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Related Items**:
  - [CockroachDB v26.4 (v26.4.3, Dec 2026): Skip-Level Annual Upgrades, Custom Internode RPC Preview & RLS/SAN Security Hardening](./cockroachdb-264-skip-level-upgrades-custom-rpc-and-rls-san-hardening-2026.md)
  - [CockroachDB v26.2 LTS, v26.4 GA & Spanner Omni (2026 Refresh)](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
  - [CockroachDB 25.2/25.4 LTS & 26.1 (2025–2026): C-SPANN, Go 1.25 FIPS 140-3 & Isolation Fixes](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Upgrading staging and `Fleet` clusters to **CockroachDB `v26.4` (`v26.4.3`, Dec 16, 2026)** unlocks two major operational gains—**skip-level annual `.4` upgrades** (`v26.4` → `v27.4`) and a **Preview custom internode RPC framework (`--use-new-rpc`)** replacing gRPC to reduce cluster CPU—but simultaneously enforces **strict breaking security hardening** across Row-Level Security (RLS), SAN-required mTLS client certificates, `BACKUP`, and changefeeds. In particular, non-privileged SQL logins under `security.client_cert.san_required.enabled` will **fail immediately** if an HBA `cert` rule lacks an explicit `map` (`server.identity_map.configuration`) or `SUBJECT` DN binding, telemetry/maintenance roles running `ANALYZE` or `CREATE STATISTICS` on RLS tables now require `MAINTAIN`, `SHOW STATISTICS`/`SHOW HISTOGRAM` error for RLS-restricted users and require `SELECT`, and starting **any** node with `--use-new-rpc` before `v26.4` upgrade finalization causes internode connection timeouts.

## 2. Pre-Flight Security & Privilege Audit (`v26.4` Hardening)

Complete every item below **before** rolling the first `v26.4` binary onto a staging or `Fleet` cluster ([What's New in v26.4](https://docs.cockroachlabs.com/docs/releases/v26.4)):

1. **Non-Admin `LEAKPROOF` UDF Audit (RLS Bypass Fix)**:
   - In `v26.4`, marking a function `LEAKPROOF` via `CREATE FUNCTION`, `CREATE OR REPLACE FUNCTION`, or `ALTER FUNCTION` requires membership in the `admin` role (`NOT LEAKPROOF` is unchanged).
   - Existing `LEAKPROOF` UDFs owned by non-admin users are **not** silently modified, but CockroachDB logs upgrade warnings. Query `pg_proc` pre-upgrade and either revoke `LEAKPROOF` or transfer ownership to a vetted admin role so RLS predicates cannot be bypassed via side-channel UDFs.
2. **SAN-Required Client Certificate Binding (`security.client_cert.san_required.enabled`)**:
   - Previously, an HBA certificate rule omitting the `map` option could accept a client cert without verifying binding to the requested non-privileged SQL user.
   - In `v26.4`, **every non-privileged SQL user** under `security.client_cert.san_required.enabled = true` must be explicitly bound either via an identity map (`map=...` in HBA referencing `server.identity_map.configuration`) or an exact subject DN (`SUBJECT` role option). Also verify `--node-cert-san` / `--node-cert-distinguished-name` and `--root-cert-san` / `--root-cert-distinguished-name` on `cockroach start` ([`cockroach start`](https://docs.cockroachlabs.com/docs/stable/cockroach-start), [SQL Authentication](https://docs.cockroachlabs.com/docs/stable/security-reference/authentication)).
3. **RLS Statistics & Telemetry Role Grants**:
   - `CREATE STATISTICS` and `ANALYZE` on RLS-enabled tables now require the **`MAINTAIN`** privilege for any user subject to RLS policies (admins, `BYPASSRLS`, automatic stats collection, and table owners without `FORCE ROW LEVEL SECURITY` are exempt).
   - `SHOW STATISTICS` and `SHOW HISTOGRAM` now **return an error** for users whose RLS policies restrict visible rows, and both commands strictly require **`SELECT`** (holding only `INSERT` or `MAINTAIN` is no longer sufficient). Statement bundles collected by restricted users omit table statistics rather than failing.
4. **Legacy `BACKUP`, Schema Rename & External Changefeed Checks**:
   - **Pre-22.2 `BACKUP` Privilege Removed**: `BACKUP DATABASE` / `BACKUP TABLE` strictly requires the `BACKUP` privilege (old `CONNECT`/`SELECT`/`USAGE`/`EXECUTE` fallbacks are gone).
   - **Function/Procedure Renames**: `ALTER FUNCTION ... RENAME` and `ALTER PROCEDURE ... RENAME` now require `CREATE` on the containing schema (matching PostgreSQL).
   - **External Changefeeds**: Creating a changefeed to an external sink now requires `EXTERNALIOIMPLICITACCESS` by default (`changefeed.permissions.require_external_io_implicit_access.enabled = true`), except for `s3`, `gs`, and Azure with explicit external credentials.

## 3. Upgrade Sequencing & Custom Internode RPC Canary (`--use-new-rpc`)

### Step-by-Step Staging & Canary Sequence

| Phase                                 | Action                                                                                                          | Mandatory Guardrail (Primary Source)                                                                                                                                                                                                                             |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Pre-Upgrade Gate**               | Verify cluster is on `v26.2` or `v26.3`; confirm **zero** nodes have `--use-new-rpc` set                        | Upgrading to `v26.4` requires `v26.2`/`v26.3`; `--use-new-rpc` is **incompatible** with earlier versions and must be removed if erroneously set on `v26.2`/`v26.3` ([Upgrade CockroachDB](https://docs.cockroachlabs.com/docs/stable/upgrade-cockroach-version)) |
| **2. Rolling Binary Upgrade**         | Replace binary one node at a time (`v26.4.3`), wait for rejoin & `cockroach sql -e 'select 1'`                  | **Do NOT pass `--use-new-rpc`** during the rolling upgrade or binary-replacement restart                                                                                                                                                                         |
| **3. Finalization**                   | Finalize `v26.4` cluster version; inspect logs for non-admin `LEAKPROOF` UDF warnings                           | Note: future `.4` → `.4` annual skip-level upgrades apply migrations for every skipped major version and take **~2x longer** to finalize                                                                                                                         |
| **4. Baseline Capture**               | Record 24–72h staging CPU, Raft/KV p50/p99 latency, and internode RPC throughput on default **gRPC**            | Establishes clean A/B baseline before enabling Preview RPC                                                                                                                                                                                                       |
| **5. Rolling `--use-new-rpc` Canary** | Restart one canary node first, then remaining nodes with `cockroach start --use-new-rpc`                        | `v26.4` nodes accept **both** gRPC and the new RPC framework simultaneously, allowing rolling mixed-mode cutover after finalization ([`cockroach start`](https://docs.cockroachlabs.com/docs/stable/cockroach-start))                                            |
| **6. CLI Tooling Parity**             | Note that `cockroach gen` / admin CLI commands still connect over gRPC unless explicitly passed `--use-new-rpc` | Verify monitoring/CLI scripts do not assume automatic protocol switch ([`cockroach gen`](https://docs.cockroachlabs.com/docs/stable/cockroach-gen))                                                                                                              |

### Failure Modes & Rollback Criteria

1. **Premature `--use-new-rpc` Timeouts**: Starting a node with `--use-new-rpc` before `v26.4` finalization triggers internode connection timeout errors. Rollback is immediate: restart the node without `--use-new-rpc` (default gRPC remains active on all `v26.4` peers).
2. **Silent Service-Account Lockouts**: Apps using mTLS client certs without an HBA `map` or `SUBJECT` binding fail authentication immediately on `v26.4` cutover—test every workload identity in staging with `security.client_cert.san_required.enabled = true` first.
3. **Broken Cron `ANALYZE` / `BACKUP` Jobs**: Scheduled maintenance scripts running under least-privilege roles fail on `ANALYZE` (missing `MAINTAIN`), `SHOW STATISTICS` (missing `SELECT` or RLS-restricted), or `BACKUP` (missing explicit `BACKUP` privilege).

## 4. Cross-Platform, Wasm & Android Implications

- **Linux / Container / Nix `Fleet` Nodes**: CockroachDB `v26.4` targets Linux server nodes (`x86_64` / `aarch64`) and FIPS-ready runtimes; keep `--use-new-rpc` as an explicit NixOS/systemd or container flag toggled only post-finalization.
- **Browser Wasm & Android Clients**: Clients connect via PostgreSQL wire protocol / HTTP APIs rather than internode RPC, so `--use-new-rpc` is transparent to client SDKs, while RLS `LEAKPROOF` and SAN-binding hardening directly strengthen multi-tenant backend isolation for web and Android apps.

## 5. Verification Status: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts (Primary Sources)**:
  - `v26.4` restricts `LEAKPROOF` UDF creation/alteration to `admin`, logs upgrade warnings for existing non-admin `LEAKPROOF` UDFs, enforces explicit HBA `map` or `SUBJECT` binding for non-privileged users when `security.client_cert.san_required.enabled` is true, requires `MAINTAIN` for `CREATE STATISTICS`/`ANALYZE` on RLS tables, requires `SELECT` and blocks RLS-restricted users from `SHOW STATISTICS`/`SHOW HISTOGRAM`, removes the deprecated pre-22.2 `BACKUP` privilege fallback, and requires `EXTERNALIOIMPLICITACCESS` for external changefeeds by default ([What's New in v26.4](https://docs.cockroachlabs.com/docs/releases/v26.4)).
  - `--use-new-rpc` is a **Preview** flag, off by default, incompatible with pre-`v26.4` versions, and must only be enabled after `v26.4` upgrade finalization; `v26.4` nodes accept both gRPC and the new RPC framework simultaneously ([`cockroach start`](https://docs.cockroachlabs.com/docs/stable/cockroach-start), [Upgrade CockroachDB](https://docs.cockroachlabs.com/docs/stable/upgrade-cockroach-version)).
  - `v26.4` is the first release eligible for skip-level annual `.4` → `.4` upgrades (`v26.4` → `v27.4`), with finalization taking roughly twice as long due to cumulative skipped-version migrations ([Upgrade CockroachDB](https://docs.cockroachlabs.com/docs/stable/upgrade-cockroach-version)).
- **Vendor Claims (Not Locally Re-Measured)**:
  - Cockroach Labs states that `--use-new-rpc` can reduce cluster CPU usage relative to gRPC ([What's New in v26.4](https://docs.cockroachlabs.com/docs/releases/v26.4)).
- **Speculation / Open Local Verification**:
  - Actual CPU percentage reduction and p99 latency delta of `--use-new-rpc` vs. gRPC on `Fleet` staging workloads has **not** been benchmarked locally yet; treat `--use-new-rpc` as staging-canary-only until measured and promoted out of Preview.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Fleet` & `Super`**: Adopting `v26.4.3` puts `Fleet`'s distributed SQL tier onto the **annual `.4` upgrade cadence** (cutting quarterly upgrade churn), while the RLS/SAN checklist prevents surprise lockouts for `Super`-managed service identities and automated `BACKUP`/`ANALYZE` jobs.
- **`id` & `Launchpad`**: Multi-tenant `Launchpad` metadata or hosted `id` relay/index services using PostgreSQL/CockroachDB RLS directly benefit from closing the `LEAKPROOF` UDF and `SHOW STATISTICS` side-channel leaks.
- **`Roc`**: Server-side `Roc` database platforms using Postgres wire drivers require zero protocol changes for `--use-new-rpc` but should surface clear privilege errors if a telemetry job hits `MAINTAIN` or `SELECT` denials on RLS tables.

## 7. Primary Citations

1. [CockroachDB Docs — What's New in `v26.4` (`LEAKPROOF`, SAN Binding, RLS `MAINTAIN`, `BACKUP`, Changefeeds, `--use-new-rpc`)](https://docs.cockroachlabs.com/docs/releases/v26.4)
2. [CockroachDB Docs — `cockroach start` (`--use-new-rpc` Preview, `--node-cert-san`, `--root-cert-san`)](https://docs.cockroachlabs.com/docs/stable/cockroach-start)
3. [CockroachDB Docs — Upgrade CockroachDB Self-Hosted (Annual `.4` Skip-Level Path & `--use-new-rpc` Upgrade Gate)](https://docs.cockroachlabs.com/docs/stable/upgrade-cockroach-version)
4. [CockroachDB Docs — `cockroach gen` (`--use-new-rpc` CLI Flag Behavior)](https://docs.cockroachlabs.com/docs/stable/cockroach-gen)
5. [CockroachDB Docs — SQL Authentication (`security.client_cert.san_required.enabled` in `v26.4`)](https://docs.cockroachlabs.com/docs/stable/security-reference/authentication)
6. [Cockroach Labs Blog — CockroachDB 26.4: One Major Upgrade a Year with Skip-Level Upgrades & Workload Identity GA (Nov 3, 2026)](https://www.cockroachlabs.com/blog/cockroachdb-26-4/)
