---
slug: openfga-cncf-incubating-weighted-graph-cel-2026
title: "OpenFGA (CNCF Incubating) in 2026: Weighted Graph Resolution, Runtime CEL Dynamic Conditions, and SQLite/MySQL Adapters"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - ../crosscutting/security-fail-closed-jurisdictions.md
  - ../crosscutting/latency-ladder.md
---

# OpenFGA (CNCF Incubating) in 2026: Weighted Graph Resolution, Runtime CEL Dynamic Conditions, and SQLite/MySQL Adapters

## Summary

Originally created by Auth0/Okta from Google's Zanzibar paper, **OpenFGA** graduated to **CNCF Incubating** status (TOC vote Oct 28, 2025; announced Nov 2025 / Jan 2026) with multi-vendor maintainers (including Grafana Labs and GitPod), community **SQLite** and **MySQL** storage adapters alongside PostgreSQL, **`ListObjects`/`ListUsers`** reverse-index endpoints, and two major 2026 engine upgrades: **Weighted Graph Resolution** (Jul 2026) and experimental **Dynamic Conditions** embedding runtime **CEL** expressions directly on relationship tuples.

## Architecture & Evolution

- **CNCF Incubation & Ecosystem Maturity**:
  - Backed by 37+ publicly acknowledged production adopters, Go/.NET/JS/Java/Python SDKs, a CLI with declarative model testing, VS Code/JetBrains IDE extensions, a Terraform provider, OpenTelemetry tracing, Prometheus metrics, and Helm charts.
  - **Storage Flexibility**: Grafana Labs contributed a **SQLite** adapter (ideal for lightweight local/edge dev and single-node homelab deployments) alongside **MySQL** (TwinTag) and **PostgreSQL**.
  - **Ergonomic Writes**: Optional Write API flags gracefully ignore duplicate tuple writes and missing tuple deletes, simplifying idempotent reconciliation loops.
- **2026 Query & Policy Upgrades**:
  - **Weighted Graph Resolution (Jul 21, 2026)**: Rolls out a weighted graph-based evaluation algorithm across `Check`, `BatchCheck`, `ListObjects`, `Expand`, and `ListUsers` to prune expensive traversal branches and stabilize tail latency on deep ReBAC graphs.
  - **Dynamic Conditions (Runtime CEL ABAC, 2026 Experimental)**: Lets operators attach Common Expression Language (CEL) predicates directly to tuples (e.g., time windows, IP ranges, tenant quotas) so ReBAC and attribute-based access control (ABAC) evaluate in one pass without duplicating policy engines.

## Design Trade-Offs & Failure Modes

- **Centralized Service Dependency vs. Local-First Capabilities**: Unlike offline-verifiable capability chains (Meadowcap, Keyhive), OpenFGA requires a live RPC call (or local replica) to evaluate `Check`/`ListObjects`, though its SQLite adapter lowers the barrier for sidecar/edge topologies.
- **Experimental CEL Surface**: Dynamic Conditions remain experimental in 2026; overly complex CEL expressions or unbounded `ListObjects` traversals on high-fanout graphs can still create latency spikes unless guarded by weighted-graph budgets and OpenTelemetry tracing.

## Cross-Platform, Wasm & Android Implications

- OpenFGA runs as a single Go server binary (Linux/macOS/container/Kubernetes) queried over gRPC/HTTP from Rust, Go, TypeScript, Cloudflare Workers, or Android backends; it does not run embedded inside browser Wasm.

## Concrete Relevance to `developing-today/code`

- **Fine-Grained AuthZ for `launchpad`, `super`, and `fleet`**: OpenFGA's CNCF-incubating governance, SQLite dev/edge adapter, idempotent tuple writes, and hybrid ReBAC + CEL Dynamic Conditions make it a strong alternative/benchmark against SpiceDB for multi-tenant workspace permissions and [Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md).

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: CNCF Incubation vote (Oct 28, 2025) and announcement (Nov 11, 2025 / Jan 7, 2026), Grafana Labs SQLite and TwinTag MySQL adapters, `ListObjects`/`ListUsers`, idempotent duplicate-write/missing-delete options, Weighted Graph Resolution rollout (Jul 21, 2026), and experimental CEL Dynamic Conditions are documented on `cncf.io` and `openfga.dev`.

## Primary Citations

- [CNCF — OpenFGA Becomes a CNCF Incubating Project (Nov 11, 2025)](https://www.cncf.io/blog/2025/11/11/openfga-becomes-a-cncf-incubating-project/)
- [OpenFGA Blog — Weighted Graph Resolution & CEL Dynamic Conditions (2026)](https://openfga.dev/blog)
- [OpenFGA Project Overview](https://openfga.dev/project)
