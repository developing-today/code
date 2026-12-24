---
slug: authzed-spicedb-zanzibar-zedtokens-new-enemy-and-mcp-authz-2026
title: "AuthZed / SpiceDB (Zanzibar ReBAC): Four Consistency Modes, ZedToken Storage, LookupResources & Securing AI Agent MCP Tool Calls"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - spicedb-mcp-tool-call-authz-and-zedtoken-for-fleet.md
  - cockroachdb-v26-4-spicedb-datastore-hardening.md
---

# `AuthZed` / `SpiceDB` (`Zanzibar` ReBAC): Four Consistency Modes, `ZedToken` Storage, `LookupResources` & Securing AI Agent MCP Tool Calls

## Summary

**`SpiceDB`** (AuthZed's open-source, Google Zanzibar-inspired ReBAC database) decouples relationship-based authorization from Google-internal Spanner while solving Zanzibar's **New Enemy Problem** via **`ZedToken`** causal snapshots (`varchar(1024)`), four explicit per-request consistency levels, reverse-index APIs (`LookupResources`, `LookupSubjects`), and 2026 patterns for **securing AI Agent MCP tool calls with fine-grained authorization**.

## Architecture & Evolution

- **Schema Language vs. Zanzibar Protobufs**:
  - Compiles a human-readable `.zed` Schema Language into Namespace Configs, explicitly separating **`relation`** (stored tuples) from **`permission`** (computed access rules, dropping Zanzibar's confusing `_this` rewrite keyword).
  - Supports modeling users, teams, and **API keys** uniformly inside the same relationship graph.
- **Four Explicit Consistency Modes (`ZedToken` = Zanzibar `Zookie`)**:
  1. `minimize_latency: true` — fastest cached read within the `--datastore-revision-quantization-interval` window (vulnerable to New Enemy races if used exclusively).
  2. `at_least_as_fresh: ZedToken` — recommended default; causally ties checks to the resource's last write or ACL change.
  3. `at_exact_snapshot: ZedToken` — deterministic point-in-time evaluation.
  4. `fully_consistent: true` — bypasses quantization cache for strict freshness at higher latency.
- **Multi-Datastore Support**: Runs over PostgreSQL, CockroachDB, Cloud Spanner, or MySQL—allowing self-hosted homelab or multi-region cloud deployments.

## Design Trade-Offs & Failure Modes

- **Dual-Write & Staleness Hazard**: Writing relationships asynchronously to SpiceDB introduces replication lag that can serve stale permissions on sensitive actions; storing the returned `ZedToken` (`varchar(1024)`) atomically alongside the protected resource row in the app DB closes the New Enemy window.
- **Call Permissions, Not Relations**: AuthZed strongly warns callers to invoke `CheckPermission` on `permission` definitions (not raw `relation`s) so authorization logic can evolve backwards-compatibly without breaking API clients.

## Cross-Platform, Wasm & Android Implications

- Exposed via gRPC/HTTP APIs consumable from Rust (`Fleet`, `Super`, `id` services), TypeScript/Cloudflare Workers, and mobile clients; pairs directly with MCP servers to authorize every AI agent tool invocation.

## Concrete Relevance to `developing-today/code`

- **`Fleet` AI Agents & MCP**: Evaluate **[`SpiceDB` ReBAC & `ZedToken` enforcement for `Fleet` AI agent MCP tool calls](spicedb-mcp-tool-call-authz-and-zedtoken-for-fleet.md)** alongside `CockroachDB v26.4` datastore hardening.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: SpiceDB's four consistency modes, `ZedToken` (`varchar(1024)` recommended column width, updated on resource create/delete/edit/ACL change), `--datastore-revision-quantization-interval`, `LookupResources`/`LookupSubjects`, dropping `_this`, Cloud Spanner + multi-datastore support, and AuthZed's guide to securing AI Agent MCP tool calls are verified from `authzed.com/docs/spicedb`.

## Primary Citations

- [AuthZed Docs — Google Zanzibar & `SpiceDB` Architecture (`LookupResources`, Schema Language, MCP AuthZ)](https://authzed.com/docs/spicedb/concepts/zanzibar)
- [AuthZed Docs — `SpiceDB` Consistency & `ZedToken` (`varchar(1024)`, New Enemy Problem)](https://authzed.com/docs/spicedb/concepts/consistency)
- [AuthZed Blog — Writing Relationships & Storing `ZedToken`s Alongside App Data](https://authzed.com/blog/writing-relationships-to-spicedb)
