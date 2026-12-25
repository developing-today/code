---
slug: openfga-cncf-incubating-2026-weighted-graph-resolution-dynamic-cel-conditions-and-zanzibar-governance-2026
title: "OpenFGA (CNCF Incubating, v1.22.1, Nov 2025 – Oct 2026): Weighted Graph Resolution, Experimental Dynamic CEL Conditions for MCP Agents & Foundation Governance vs. SpiceDB"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - openfga-v122-vs-spicedb-v156-rebac-matrix-for-super-and-mcp.md
---

# `OpenFGA` (`CNCF Incubating`, `v1.22.1`, Nov 2025 – Oct 2026): Weighted Graph Resolution, Experimental Dynamic CEL Conditions for MCP Agents & Foundation Governance vs. `SpiceDB`

## Summary

Promoted to **CNCF Incubating** on **October 28, 2025** (announced Nov 11, 2025; `v1.22.1` Oct 28, 2026; Apache-2.0), **`OpenFGA`** is the **only** open-source Zanzibar-inspired ReBAC engine owned by a neutral vendor-independent foundation (maintained by engineers from Okta, Grafana Labs, and Gitpod, with PostgreSQL, MySQL, and SQLite adapters). In 2026, OpenFGA rolled out **Weighted Graph Resolution** across `Check`, `BatchCheck`, `ListObjects`, `Expand`, and `ListUsers` (Jul 21, 2026) and introduced experimental **Dynamic Conditions** (Sep 21, 2026)—attaching runtime **CEL** ABAC expressions directly to tuples to govern context-dependent **MCP agent** tool calls.

## Architecture & Evolution

- **Governance & Storage Flexibility**:
  - Unlike vendor-owned ReBAC engines, CNCF Incubation ensures OpenFGA cannot be unilaterally relicensed or closed-sourced if a single sponsor exits.
  - Supports **PostgreSQL**, **MySQL** (contributed by TwinTag), and **SQLite** (contributed by Grafana Labs)—making local dev, CI, and lightweight edge/homelab testing frictionless.
- **2026 Query Engine & Agentic AuthZ Upgrades**:
  - **Weighted Graph Resolution (Jul 21, 2026)**: Replaces older traversal heuristics with a weighted graph planner across all five core read endpoints (`Check`, `BatchCheck`, `ListObjects`, `Expand`, `ListUsers`).
  - **Dynamic Conditions (Sep 21, 2026, experimental)**: Embeds CEL runtime expressions on tuples so ReBAC relationship checks can incorporate request-time attributes (time windows, IP/tenant constraints, MCP tool scopes).
  - **Idempotent Writes (2025–2026)**: Write API supports ignoring duplicate tuple writes and missing deletes cleanly.

## Design Trade-Offs & Failure Modes

- **Zookie Consistency vs. Foundation Governance**: Late-2026 Zanzibar comparisons highlight that among six Zanzibar-inspired open-source engines, only two provide full Zanzibar **zookie** causality tokens (`SpiceDB` excels on strict Zanzibar zookie consistency, while `OpenFGA` leads on CNCF foundation neutrality and SQLite/MySQL/PostgreSQL portability).
- **Experimental CEL Surface**: Treat `Dynamic Conditions` as experimental—pin unit tests via the `fga` CLI model tester before relying on runtime CEL guards for production agent permissions.

## Cross-Platform, Wasm & Android Implications

- Runs as a Go server (`OpenTelemetry` + Prometheus + Helm) with SDKs for Go, JS/TS, Python, Java, and .NET; Grafana Labs' SQLite adapter allows embedded single-node/CI execution alongside `Super` and `Fleet`.

## Concrete Relevance to `developing-today/code`

- **ReBAC Decision Matrix**: Compare **[`OpenFGA v1.22+` (CNCF, SQLite/PG, CEL for MCP) vs. `SpiceDB v1.56+` (Zookies, Query Planner) for `Super` & MCP agents](openfga-v122-vs-spicedb-v156-rebac-matrix-for-super-and-mcp.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: CNCF Incubation vote (Oct 28, 2025; announced Nov 11, 2025), `v1.22.1` (Oct 28, 2026), Apache-2.0 license, Grafana Labs/Gitpod maintainers & MySQL/SQLite storage adapters, Weighted Graph Resolution (Jul 21, 2026), experimental Dynamic CEL Conditions for MCP agents (Sep 21, 2026), and ignore-duplicate-writes support are verified directly from `cncf.io`, `openfga.dev/blog`, and `dev.to/kanywst` (Nov 14, 2026).

## Primary Citations

- [CNCF Official Blog — `OpenFGA` Becomes a CNCF Incubating Project (Nov 11, 2025)](https://www.cncf.io/blog/2025/11/11/openfga-becomes-a-cncf-incubating-project/)
- [OpenFGA Official Blog — Weighted Graph Resolution (Jul 21, 2026) & Dynamic CEL Conditions for MCP Agents (Sep 21, 2026)](https://openfga.dev/blog)
- [DEV Community — Zanzibar Implementations Compared (Late 2026: `SpiceDB` vs. `OpenFGA` Governance & Zookies, Nov 14, 2026)](https://dev.to/kanywst/zanzibar-implementations-compared-late-2026-spicedb-openfga-permify-keto-topaz-warrant-43nf)
