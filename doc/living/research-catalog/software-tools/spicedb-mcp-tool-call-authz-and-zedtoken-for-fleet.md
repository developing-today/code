---
slug: spicedb-mcp-tool-call-authz-and-zedtoken-for-fleet
title: "SpiceDB ReBAC & ZedToken Enforcement for Fleet AI Agent MCP Tool Calls"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - authzed-spicedb-zanzibar-zedtokens-new-enemy-and-mcp-authz-2026.md
---

# `SpiceDB` ReBAC & `ZedToken` Enforcement for `Fleet` AI Agent MCP Tool Calls

## Starter Summary

Designs a [`SpiceDB` ReBAC + `ZedToken` authorization middleware](authzed-spicedb-zanzibar-zedtokens-new-enemy-and-mcp-authz-2026.md) for `Fleet` AI agents invoking MCP tools and repo/infra mutations.

## Key Questions for `r2` Promotion

1. **Schema Design**: Model `agent`, `human_approver`, `tool`, and `repo_scope` permissions in `.zed`.
2. **Latency Budget**: Measure `at_least_as_fresh(ZedToken)` overhead per MCP tool invocation.

## Primary Citations

- [AuthZed Docs — `SpiceDB` Consistency & `ZedToken`](https://authzed.com/docs/spicedb/concepts/consistency)
