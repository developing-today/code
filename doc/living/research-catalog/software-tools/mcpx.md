# `mcpx` MCP Multiplexer

- **Status:** `Active Baseline`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#8993`, `#12459`, `#10471`, `#26810`, `#28243`
- **Related Entries:** [`id-wants-protocol.md`](../protocols-standards/id-wants-protocol.md), [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

`mcpx` is a Go-based Model Context Protocol (MCP) multiplexer and daemon that consolidates multiple downstream MCP servers behind a single interface, supporting pooled and exclusively leased sessions plus scriptable Code Mode execution to minimize LLM context bloat.

## 2. Architecture / Mechanics / Specification

- Unix daemon socket manages downstream stdio/HTTP MCP server lifecycles.
- Exclusive session leases isolate stateful resources (e.g., browsers, debuggers).
- Code Mode evaluates TypeScript snippets across consolidated tools in a single round-trip.

## 3. State of the Art & Prior Art

Comparable to MCP gateway proxies, ToolHive, and MetaMCP. Strengths: major token savings via server-side filtering and deterministic lease isolation. Limits: lifecycle/socket-probe timing races and protocol revision gating (`includeContext`) require careful regression testing.

## 4. Related Entities for Recursive Discovery

- Model Context Protocol (MCP) specification revisions
- Code Mode sandboxing & Deno/V8 isolates

## Supplemental: Relevance to `developing-today/code`

- Lives in `pkgs/mcpx/` (pinned Go `1.27.4` in CI; this VM has `go 1.24.3`).
- Active draft PRs include `#28639` (`includeContext` revision gating), `#28244`/`#28329` (socket probe timing), `#27235` (supervisor recovery), and `#27206` (composed dry-run schemas).
