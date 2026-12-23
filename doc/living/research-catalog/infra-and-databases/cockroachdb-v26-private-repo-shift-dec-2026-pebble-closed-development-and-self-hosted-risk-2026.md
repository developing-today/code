---
slug: cockroachdb-v26-private-repo-shift-dec-2026-pebble-closed-development-and-self-hosted-risk-2026
title: "CockroachDB v26.2–v26.3+ (Dec 2026): Cockroach Labs Moves CockroachDB & Pebble Development to Private Repos & Self-Hosted Architectural Risk"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - cockroachdb-closed-source-alternatives-postgres-spanner-yugabyte-for-fleet.md
  - spicedb-v156-and-authzed-materialize-ga-sep-2026-caveat-cves-query-planner-and-spanner-gc-2026.md
---

# `CockroachDB` `v26.2`–`v26.3+` (Dec 2026): Cockroach Labs Moves `CockroachDB` & `Pebble` Development to Private Repos & Self-Hosted Architectural Risk

## Summary

In **December 2026**, Cockroach Labs announced (_"Protecting Cockroach Labs' Source Code in the Age of AI"_) that new versions of **`CockroachDB`**—and its underlying **`Pebble` LSM storage engine**—are moving to **private repositories**, ending the era where public GitHub repos tracked current releases. Public repository tags halted at **`v26.2`** (GA Apr 27, 2026; supported through Apr 27, 2027 alongside **`v25.4` LTS** through May 3, 2027), while **`v26.3`** (shipped Aug 19, 2026) and newer releases are developed privately—significantly raising long-term lock-in and auditability risk for self-hosted open-source stacks.

## Architecture & Evolution

- **Four-Stage Open-to-Closed Trajectory (2015 – Dec 2026)**:
  1. **Open Source (Initial Launch)**: Apache-licensed distributed PostgreSQL-compatible Raft SQL database.
  2. **2019 — Business Source License (BSL)**: Source-available with delayed open-source conversion.
  3. **2024 — CockroachDB Software License (CSL)**: Consolidated commercial/source-available licensing while keeping GitHub public.
  4. **December 2026 — Private Repositories**: Moved active `CockroachDB` and `Pebble` development completely private (citing AI coding agents scraping public repositories), leaving `v26.2` as the last publicly tagged minor line.
- **Current Support Windows (as of Dec 14, 2026)**:
  - **`v26.2` (`v26.2.0`–`v26.2.6`)**: GA (pre-LTS patches), released `2026-04-27`, EOL `2027-04-27`.
  - **`v25.4` (`v25.4.10+`)**: LTS, released `2026-05-03`, EOL `2027-05-03`.

## Design Trade-Offs & Failure Modes

- **Self-Hosted Auditability & Fork Risk**: Losing public source access for both `CockroachDB` and `Pebble` means self-hosted homelab/open-source users cannot inspect patches, build from Nix source cleanly, or avoid enterprise license walls past `v26.2`.
- **Impact on Downstream Tools (`SpiceDB`)**: Because `SpiceDB` supports PostgreSQL, CockroachDB, and Google Cloud Spanner, teams prioritizing open-source self-hosting should default to **PostgreSQL** (with `Patroni` / `CloudNativePG`) on homelab/bare metal, or **Google Cloud Spanner** when spending GCP credits.

## Cross-Platform, Wasm & Android Implications

- Pure server-side SQL tier; client compatibility stays standard PostgreSQL wire protocol (`sqlx`/`tokio-postgres`/`pgx`), making migration to vanilla PostgreSQL or Spanner PostgreSQL-interface straightforward if CockroachDB-specific DDL is avoided.

## Concrete Relevance to `developing-today/code`

- **Database Strategy**: Compare **[open-source & GCP-credit alternatives to `CockroachDB` (`PostgreSQL` + `CloudNativePG`, `Spanner`, `YugabyteDB`) for `Fleet` & `Super`](cockroachdb-closed-source-alternatives-postgres-spanner-yugabyte-for-fleet.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `CockroachDB v26.2` (`2026-04-27` – `2027-04-27`) and `v25.4` LTS (`2026-05-03` – `2027-05-03`) support windows are verified from `docs.cockroachlabs.com/docs/releases` (Dec 14, 2026); the Dec 2026 shift of `CockroachDB` and `Pebble` to private repositories (public tags stopping at `v26.2` while `v26.3` shipped Aug 19, 2026 privately, referencing Peter Mattis's _"Protecting Cockroach Labs' Source Code in the Age of AI"_) is verified from Dec 19, 2026 community/press reporting (`dev.to` / HN digest).

## Primary Citations

- [Cockroach Labs Docs — Supported `CockroachDB` Releases (`v25.4` LTS & `v26.2`, Dec 14, 2026)](https://docs.cockroachlabs.com/docs/releases)
- [DEV Community — `CockroachDB` & `Pebble` Move to Private Repositories in Dec 2026 (Dec 19, 2026)](https://dev.to/leandrocaladoapiglitch/ai-just-made-open-source-a-liability-cockroachdb-is-the-first-database-to-admit-it-5bi0)
- [Cockroach Labs — PostgreSQL-Compatible Distributed SQL & Vector Positioning (Jun 29, 2026)](https://www.cockroachlabs.com/blog/postgresql-compatible-databases-ai-scale/)
