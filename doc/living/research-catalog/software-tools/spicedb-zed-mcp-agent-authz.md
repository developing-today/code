# SpiceDB `zed mcp` & Fine-Grained Authorization for AI Agent MCP Tool Calls

- **Slug**: `spicedb-zed-mcp-agent-authz`
- **Category**: `software-tools`
- **Lane**: `lane-4 (databases-authz-infra)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [Zanzibar OSS Implementations (Late-2026 Audit)](./zanzibar-oss-implementations-2026-audit.md)
  - [MCPx](./mcpx.md)
  - [Security Fail-Closed & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Overview

As AI agents execute side-effecting tool calls over the **Model Context Protocol (MCP)**, coarse-grained API keys create confused-deputy risks where an agent acts beyond the invoking user's permissions. AuthZed now documents a dedicated pattern for **securing an agent's MCP tool calls with fine-grained ReBAC** and ships a built-in **`zed mcp`** subcommand (`zed mcp experimental-run` exposing an HTTP MCP endpoint at `http://localhost:9999/mcp`) for inspecting schemas, relationships, and permission checks from agent harnesses.

## Initial Verified Findings (Late 2026)

- **Tool-Call Gating Pattern**: Before executing an MCP tool, the gateway evaluates a SpiceDB `CheckPermission` combining the delegating user, the agent identity, the target resource, and dynamic JSON caveat context (`--caveat-context`), enforcing strict `ZedToken` freshness (`--consistency-at-least` / `--consistency-full`).
- **Developer Workflow**: `zed mcp experimental-run` lets coding agents validate schema changes and trace `explain` trees directly against a local SpiceDB dev instance.

## Open Questions for Deep Research (`r2`)

1. Analyze delegation chains (`user -> agent -> subagent`) in Zanzibar schemas with time-bounded caveats and revocation propagation.
2. Benchmark per-tool-call SpiceDB check latency overhead inside `MCPx` and `Super` agent loops.
3. Compare SpiceDB ReBAC tool gating against Cedar ABAC policies for stateless parameter validation.

## Primary Links

- [AuthZed Docs — Installing Zed & `zed mcp` Reference](https://authzed.com/docs/spicedb/getting-started/installing-zed)
