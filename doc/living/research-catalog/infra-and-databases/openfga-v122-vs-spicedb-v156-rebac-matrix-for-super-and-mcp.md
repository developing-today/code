---
slug: openfga-v122-vs-spicedb-v156-rebac-matrix-for-super-and-mcp
title: "Decision Matrix: OpenFGA v1.22+ (CNCF, SQLite/PG, Dynamic CEL) vs. SpiceDB v1.56+ (Zookies) for Super & MCP Agents"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - openfga-cncf-incubating-2026-weighted-graph-resolution-dynamic-cel-conditions-and-zanzibar-governance-2026.md
---

# Decision Matrix: `OpenFGA v1.22+` (CNCF, SQLite/PG, Dynamic CEL) vs. `SpiceDB v1.56+` (Zookies) for `Super` & MCP Agents

## Starter Summary

Weighs [`OpenFGA v1.22.1` (CNCF Incubating, Weighted Graph Resolution, Dynamic CEL Conditions)](openfga-cncf-incubating-2026-weighted-graph-resolution-dynamic-cel-conditions-and-zanzibar-governance-2026.md) against `SpiceDB v1.56.2+` for `Super`, `Fleet`, and MCP tool-call authorization.

## Key Questions for `r2` Promotion

1. **Zookie Requirement**: Identify which `Super`/`Fleet` permission mutations strictly need Zanzibar zookie read-after-write causality.
2. **MCP CEL Guardrails**: Prototype an `OpenFGA` Dynamic Condition restricting MCP tool scopes by repo/branch/time window.

## Primary Citations

- [OpenFGA Official Blog](https://openfga.dev/blog)
