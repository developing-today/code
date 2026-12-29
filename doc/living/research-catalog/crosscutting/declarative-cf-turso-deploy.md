# Declarative Cloudflare & Turso Deployment

- **Status:** `Deep Research Complete`
- **Category:** `crosscutting`
- **Lane:** `lane-4` (`databases-authz-infra`)
- **Tracking Issue(s):** `#20785`, `#27686`, `#8805`, `#25896`, `#4988`
- **Related Entries:** [`../software-tools/cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md), [`../software-tools/turso-libsql.md`](../software-tools/turso-libsql.md), [`../topics-concepts/version-algebra-git-tags.md`](../topics-concepts/version-algebra-git-tags.md), [`../databases-authz-infra/spiffe-spire-workload-identity-k8s-talos-2026.md`](../databases-authz-infra/spiffe-spire-workload-identity-k8s-talos-2026.md), [`../software-tools/duckdb-duckpgq-iceberg-r2-edge-analytics.md`](../software-tools/duckdb-duckpgq-iceberg-r2-edge-analytics.md)
- **Last Updated:** `2026-12-20`
- **Last Researched:** `2026-12-20`
- **Next Refresh:** `2027-03-20`

## 1. Overview & Motivation

Infrastructure-as-code discipline keeping every **Cloudflare Worker**, **D1 database**, **R2 bucket** (and R2 Data Catalog), **KV namespace**, **Queue**, **Cron Trigger**, **Durable Object**, and **Turso (libSQL)** database declaratively tracked in version control—with zero committed secrets, reproducible post-deploy smoke checks, and synchronized schedule governance (`doc/fleet-schedule-registry.md`).

## 2. Tooling Split & 2026 State of the Art (Verified)

### Two-Layer Declarative Boundary: OpenTofu + Wrangler

- **Account & Resource Provisioning (OpenTofu `1.10+` + Cloudflare Provider `v5.x`):**
  - **OpenTofu 1.10+** added native **OCI registry mirrors** (`oci_mirror`) for distributing providers and modules through standard container registries, plus built-in `decode_tfvars` / `encode_tfvars` functions ([What's New in OpenTofu 1.10](https://opentofu.org/docs/v1.10/intro/whats-new/)).
  - **Cloudflare Provider `v5.x`** (actively maintained through late 2026; [OpenTofu Registry — Cloudflare v5](https://search.opentofu.org/provider/cloudflare/cloudflare/v5.1.0)) manages account-level DNS, Zero Trust, R2 buckets, D1/KV resource creation, and WAF/routing rules declaratively.
  - **Critical OpenTofu 1.10 State-Locking Warning (Verified):** OpenTofu 1.10 changed its **PostgreSQL state-backend locking mechanism**; never run OpenTofu 1.10+ and pre-1.10 clients concurrently against the same PostgreSQL state database or state corruption can occur ([OpenTofu 1.10 Release Notes](https://opentofu.org/docs/v1.10/intro/whats-new/)).
- **Application Binding & Code Deploy (Wrangler `wrangler.toml` / `wrangler.jsonc`):**
  - Keep Worker code, Durable Object migrations, `compatibility_date`, and `triggers.crons` in `wrangler.toml`/`wrangler.jsonc` per service, referencing real provisioned resource IDs (never stale placeholder UUIDs) and syncing Surface 7 crons with `doc/fleet-schedule-registry.md` in the same PR.

### Turso & Secret-Zero Governance

- **Declarative Turso Schema & Groups:** Separate control-plane provisioning (database groups, primary/replica regions, PITR retention via Turso Platform API / OpenTofu) from versioned SQL schema migrations run in CI before Worker cutover.
- **Secret-Zero Hygiene:** Never store secret values in git or `.tfvars`. Document required secret **names** explicitly (e.g., `CLOUDFLARE_API_TOKEN`, `TURSO_API_TOKEN`, `TURSO_AUTH_TOKEN`, `LIBSQL_AUTH_TOKEN`), prefer **GitHub Actions OIDC** / **SPIFFE-federated** ephemeral credentials where supported, and bind runtime secrets via `wrangler secret put` or OpenBAO sync.

## 3. Failure Modes & Drift Prevention

| Failure Mode                                      | Cause                                                                                        | Mitigation                                                                                                                             |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| **OpenTofu vs. Wrangler Resource Tug-of-War**     | Both OpenTofu and Wrangler attempt to manage the same Worker script/bindings                 | Strict ownership split: OpenTofu owns DNS/R2/KV/D1/WAF shell resources; Wrangler owns Worker script versions, DO migrations, and crons |
| **Unregistered Cron Triggers (Shadow Schedules)** | Adding `triggers.crons` in `wrangler.toml` without updating `doc/fleet-schedule-registry.md` | CI check diffing `wrangler.toml` `crons` against Surface 7 of `doc/fleet-schedule-registry.md`                                         |
| **OpenTofu 1.10 PG Lock Corruption**              | Mixed OpenTofu `< 1.10` and `>= 1.10` CI runners sharing one PG backend                      | Pin exact OpenTofu version in Nix flake (`flake.nix`) and CI workflows                                                                 |
| **Stale Placeholder UUIDs in Repo**               | Copying example `database_id` / `kv_namespace_id` before live provisioning                   | Validate non-placeholder IDs and run live `/health` + schema-version smoke tests post-deploy                                           |

## 4. Concrete Relevance to `developing-today/code`

- **`pkgs/id/hosted-worker` & Surface 7 (`#27686`, `#8805`, `#25896`, `#4988`):** Keeps `pkgs/id/hosted-worker/wrangler.toml`, OpenFeature/Flagship bindings (`#25896`), and `doc/fleet-schedule-registry.md` Surface 7 synchronized when Wave 3 `id-hosted-worker` deploys.
- **Current Blocker (Verified):** Live Turso automation remains `BLOCKED` in producer sandboxes lacking `TURSO_API_TOKEN`, `TURSO_AUTH_TOKEN`, and `LIBSQL_AUTH_TOKEN` (names only); run live provisioning exclusively from authenticated CI or operator workstations with pinned OpenTofu/Wrangler versions from Nix.

## 5. Primary Citations & Links

- What's New in OpenTofu 1.10 (OCI Mirrors & PG Backend Locking): https://opentofu.org/docs/v1.10/intro/whats-new/
- OpenTofu Registry — Cloudflare Provider `v5.x`: https://search.opentofu.org/provider/cloudflare/cloudflare/v5.1.0
