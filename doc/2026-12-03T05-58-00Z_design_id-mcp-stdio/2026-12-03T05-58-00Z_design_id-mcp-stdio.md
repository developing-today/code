# ID MCP stdio host slice

Issue: [#10405](https://github.com/developing-today/code/issues/10405), S3. This slice adds the ID CLI host for the already-built `McpGateway` transport-neutral JSON-RPC surface.

## Request and current state

The #10405 design calls for an ID general MCP server, separate from the fixed agent-in-worlds bridge. `id-caps::McpGateway` already handles JSON-RPC lines, merged `tools/list`, and staged attach/detach. It accepts a host-supplied publication resolver and endpoint client. The current code has no `id mcp` command or stdio transport, and no graph-backed MCP publication record to resolve IDs and URIs yet.

## Decision

- Expose `id mcp serve` as the stdio host. It reads one JSON-RPC object per line, writes any response as one JSON line, flushes after each input, and exits cleanly at EOF.
- After a management tool call, the host advances the gateway tick before emitting any queued `tools/list_changed` notification. Other requests do not repoll every attached endpoint.
- The first CLI host deliberately supplies an empty publication resolver and an unavailable upstream client. Attach attempts therefore return an explicit unresolved result; no endpoint is inferred from an ID or URI and nothing is falsely attached. `initialize`, `tools/list`, `ping` and `id_mcp_status` remain useful to a stdio client.
- The graph publication record, graph-backed resolver, endpoint transport, and iroh serving remain later #10405 slices. The record should live in the server admin's namespace by default, following D5, and carry no credentials. Its fields and authorization are not settled by this transport slice.

Why: #10405 D3 requires the host to supply resolution and forwarding, while the gateway itself owns the MCP protocol and attach lifecycle. No MCP publication record exists in the ID graph today. Landing the transport boundary separately provides an observable CLI and keeps unresolved graph state fail-closed rather than guessing a URL or trusting an endpoint embedded in an unverified world manifest.

## Verified when

`id mcp serve` accepts an `initialize` request followed by `tools/list`, responds with ID server information and the built-in management tools, and exits successfully when stdin reaches EOF. The same integration test fails on the current main binary because `mcp` is not yet a CLI subcommand.

## Next slice

Define and validate the signed MCP publication record in the ID admin namespace, then provide the graph-backed `McpPublicationResolver` and a real `McpEndpointClient`. Only then can attach requests resolve a world or URI to a live endpoint.
