# CockroachDB & Pebble Private-Repo Transition (Sep–Dec 2026): `v26.2.15` LTS vs. `v26.4.3`, Pebble Supply-Chain Risk, and Exit-Path Audit for `Super` & `Fleet`

- **Catalog Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Batch / Series**: `lane4-b074` (`research-library-lane4-b074-v1`)
- **Last Verified**: 2026-12-24
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Cockroach Labs Blog — Protecting Cockroach Labs' Source Code in the Age of AI (Peter Mattis, Sep 15, 2026)](https://www.cockroachlabs.com/blog/source-code-protection/)
  - [What's New in CockroachDB `v26.2` (`v26.2.15` LTS released Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v26.2)
  - [What's New in CockroachDB `v26.4` (`v26.4.3` released Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v26.4)
  - [Cockroach Labs Releases Overview & LTS Support Policy](https://docs.cockroachlabs.com/docs/releases)
  - [CockroachDB Closed Source: What Developers Should Do Now (Dec 20, 2026)](https://vickybytes.com/blog/cockroachdb-closed-source-what-developers-should-do)
  - [TMCnet — Cockroach Labs Takes CockroachDB and Pebble Private (Dec 18, 2026)](https://insight.tmcnet.com/insight/cockroach-labs-takes-cockroachdb-and-pebble-private-832987)
  - [SIXE — CockroachDB Alternatives & Version Visibility Analysis (Dec 21, 2026)](https://sixe.eu/news/cockroachdb-alternatives)

## Executive Summary

On **September 15, 2026** (resurfacing widely across the engineering community on December 18, 2026), Cockroach Labs announced that future development of both **CockroachDB** and its RocksDB-compatible Go storage engine **Pebble** (`cockroachdb/pebble`) has moved to **private repositories** ([Peter Mattis, Sep 15, 2026](https://www.cockroachlabs.com/blog/source-code-protection/)). Existing public repositories remain online as unmaintained historical snapshots—with public source tags stopping at **`v26.2`** (`v26.2.15` LTS shipped December 16, 2026; LTS support runs through **May 5, 2027**), while **`v26.3`** and **`v26.4`** (`v26.4.3` shipped December 16, 2026) are distributed as closed-source binaries.

The **CockroachDB Software License (CSL)** (consolidated in November 2024 after the 2019 BSL move), pricing, and existing customer rights did not change—the shift is strictly from **source-available** to **private-source** for the core database and Pebble, while peripheral Go utility libraries (`errors`, `apd`, `redact`, `datadriven`) remain public. For `Super`, `Fleet`, and homelab infrastructure—building on our earlier [CockroachDB `26.2` LTS / `26.4` GA refresh](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md) and [skip-level upgrade & RLS hardening notes](./cockroachdb-264-skip-level-upgrades-custom-rpc-and-rls-san-hardening-2026.md)—this introduces two distinct engineering impacts: **loss of source-level debugging/auditability in `v26.3+`**, and a **hard supply-chain cutoff for any Go project embedding `cockroachdb/pebble`**.

## 1. Timeline & Source-Visibility Boundary

| Milestone                          | Date         | License / Visibility Model                                                                                           | Practical Boundary                                                                                     |
| ---------------------------------- | ------------ | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| **Apache 2.0 → BSL**               | 2019         | Business Source License (3-year conversion to Apache 2.0)                                                            | Source public; commercial DBaaS restricted.                                                            |
| **CSL Consolidation**              | Nov 18, 2024 | CockroachDB Software License (free tier under $10M annual revenue; telemetry required; excludes government entities) | Source still publicly readable on GitHub, but no longer OSI open source.                               |
| **Private-Repo Transition**        | Sep 15, 2026 | Same CSL terms; **CockroachDB + Pebble moved to private repos**                                                      | Public repos frozen as historical snapshots; outside core PRs closed (bug/CVE reports still accepted). |
| **`v26.2.15` (LTS) vs. `v26.4.3`** | Dec 16, 2026 | `v26.2` is the last major line with public source tags; `v26.3+` / `v26.4+` are binary-only                          | `v26.2` LTS ends **May 5, 2027**; upgrading past `v26.2` forfeits source inspection.                   |

### Stated Rationale vs. Independent Engineering Trade-Offs

- **Vendor Rationale**: Cockroach Labs cited two AI-driven pressures—(1) AI-assisted vulnerability discovery potentially outpacing patch distribution on public repos, and (2) AI-assisted functional reproduction of core IP at scale ([Cockroach Labs blog](https://www.cockroachlabs.com/blog/source-code-protection/)).
- **Operational Reality**: Removing public source eliminates independent code audits, breaks source-level root-cause debugging for production incidents (e.g., planner regressions, Raft/Pebble I/O stalls), and forces regulated buyers to rely on vendor Trust Portal attestations rather than code review ([TMCnet](https://insight.tmcnet.com/insight/cockroach-labs-takes-cockroachdb-and-pebble-private-832987)).

## 2. Technical Delta Across the Visibility Line (`v26.2.15` LTS vs. `v26.4.3`)

Even as source went private, CockroachDB shipped substantial SQL and operational upgrades on **December 16, 2026**:

| Release              | Key Verified Technical Changes ([v26.2 docs](https://docs.cockroachlabs.com/docs/releases/v26.2), [v26.4 docs](https://docs.cockroachlabs.com/docs/releases/v26.4))                                                                                                                                                                                                                                                                                                                  | Visibility & Support                                    |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------- |
| **`v26.2.15` (LTS)** | Enforces view-owner underlying table privileges + PostgreSQL-compatible `security_invoker` views; `ALTER TABLE ENABLE/DISABLE TRIGGER`; canary table statistics (`sql.stats.canary_fraction`, `canary_stats_mode`, `EXPLAIN` stats-mode visibility); `bulkio.import.row_count_validation.mode` (`off`/`async`/`sync`); `skip_unique_checks` + `INSPECT` validation for `REGIONAL BY ROW`.                                                                                            | Last public-source major line; LTS ends **2027-05-05**. |
| **`v26.4.3`**        | Statement-level (`FOR EACH STATEMENT`) triggers with `REFERENCING OLD/NEW TABLE` transition tables; `DROP TYPE ... CASCADE`; `ALTER COLUMN SET DATA TYPE` with automatic secondary-index rewrite; encrypted online fast restores (`WITH EXPERIMENTAL COPY`); `IMPORT INTO ... WITH execution_locality`; secondary-index-accelerated row-level TTL (`sql.ttl.index_scan.auto_max_expired_fraction`, default `0.05`); fixed LDR destination PTS bug that could resurrect deleted rows. | **Private source** (binary-only under CSL).             |

## 3. Pebble Storage Engine & Fork Ecosystem Impact

1. **`cockroachdb/pebble` Supply-Chain Freeze**: Because Pebble moved private alongside CockroachDB, Go projects embedding Pebble directly will receive **no further upstream commits or security fixes** on the public repository. Any Go dependency tree pulling Pebble must pin an audited pre-cutoff commit and plan migration to an actively maintained open-source storage engine (or Rust-native engines like `redb`/SlateDB via FFI where appropriate).
2. **Fork Fragmentation**: Existing community/vendor forks start from older snapshots under earlier licenses—for example, Oxide maintains an internal fork of CockroachDB `22.1`, and an independent AGPL fork (**Tardigrade**) branched from the last permissively licensed release ([Dec 20, 2026 guide](https://vickybytes.com/blog/cockroachdb-closed-source-what-developers-should-do)). Neither tracks `26.x` features or security fixes.

## 4. Concrete Action Plan for `Super`, `Fleet`, and Homelab

1. **Audit Any Pebble or CockroachDB Dependencies**: Check `go.mod` / container manifests for `cockroachdb/pebble` and CockroachDB version pins (per our [LTS vs. Innovation evaluation](./cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super.md)); treat `v26.2.15` LTS as a time-boxed runway ending **May 5, 2027** if source auditability is a hard requirement.
2. **Preserve PostgreSQL Wire & SQL Portability**: Avoid coupling `Super` / `Fleet` schemas to CockroachDB-only private-source features so workloads remain cleanly portable across [Google Cloud Spanner (PG interface)](./gcp-spanner-late-2026-default-isolation-parameterized-views-queues-and-direct-connectivity-2026.md) for managed global scale and [AlloyDB Omni / CloudNativePG / Turso](./gcp-alloydb-omni-184-operator-182-vs-turso-and-cockroachdb-2026.md) for self-hosted and edge deployments.
3. **Require Standard Export & Exit-Path Tests**: If any workload stays on CockroachDB `v26.4+` under CSL, enforce periodic logical export/restore tests to standard PostgreSQL (`pg_dump`/CSV/Parquet) so switching costs stay bounded if pricing, telemetry, or licensing terms shift again.
