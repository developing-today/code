---
created: 2026-12-20
last-modified: 2026-12-29
revision: 2
---

# `mcpx` MCP Multiplexer & Code Mode Runtime

- **Status:** `Deep Research Complete`
- **Category:** `software-tool`
- **Lane:** `lane-3 (languages-apps-runtimes)`
- **Tracking Issue(s):** `#8993`, `#12459`, `#10471`, `#26810`, `#28243`, `#20785`
- **Related Entries:** [`id-wants-protocol.md`](../protocols-standards/id-wants-protocol.md), [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md), [`go-126-to-127-2026-green-tea-gc-30pct-faster-cgo-encoding-json-v2-crypto-mldsa-and-small-alloc-paths-vs-rust-and-zig-for-fleet-and-id-2026.md`](../languages-apps-runtimes/go-126-to-127-2026-green-tea-gc-30pct-faster-cgo-encoding-json-v2-crypto-mldsa-and-small-alloc-paths-vs-rust-and-zig-for-fleet-and-id-2026.md), [`cloudflare-workerd.md`](cloudflare-workerd.md)
- **Last Updated:** `2026-12-29`
- **Next Refresh:** `2027-03-21`

## 1. Overview & Motivation

`mcpx` (`pkgs/mcpx/`) is a Go-based Model Context Protocol (MCP) multiplexer and local daemon that consolidates multiple downstream MCP servers (stdio and Streamable HTTP) behind a single client interface. It solves three practical scaling problems in multi-tool agent workflows:

1. **Context Window Bloat**: Exposing dozens of raw MCP tool schemas directly to an LLM consumes tens of thousands of tokens per turn; `mcpx` supports consolidated discovery and **Code Mode** (evaluating short TypeScript scripts across downstream tools in one round-trip with server-side filtering).
2. **Stateful Tool Isolation**: Downstream servers that own mutable state (headless browsers, debuggers, DB transactions) cannot safely be multiplexed concurrently; `mcpx` distinguishes **pooled** sessions from **exclusively leased** sessions.
3. **Process & Socket Lifecycle Management**: A persistent Unix domain socket daemon amortizes downstream cold-start latency and supervises crashed child processes.

## 2. Architecture & MCP Specification Evolution (2024–2026)

Because `mcpx` sits in the middle as both an MCP server (facing agents) and an MCP client (facing downstream servers), protocol revision drift is its primary compatibility surface. The upstream MCP specification underwent major architectural shifts across five releases:

| MCP Spec Revision | Key Protocol & Security Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Direct Impact on `mcpx`                                                                                                                                                                                                 |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`2024-11-05`**  | Initial stdio + HTTP+SSE transport; `Origin` check against DNS rebinding                                                                                                                                                                                                                                                                                                                                                                                                                  | Legacy baseline for older downstream servers                                                                                                                                                                            |
| **`2025-03-26`**  | Replaced HTTP+SSE with **Streamable HTTP** + `Mcp-Session-Id`; added OAuth 2.1, tool annotations (untrusted by default), JSON-RPC batching                                                                                                                                                                                                                                                                                                                                                | Multiplexer must track per-downstream session IDs and treat tool annotations as untrusted                                                                                                                               |
| **`2025-06-18`**  | **Removed JSON-RPC batching**; required `MCP-Protocol-Version` HTTP header; RFC 9728 Protected Resource Metadata + RFC 8707 resource indicators; banned token passthrough; added elicitation                                                                                                                                                                                                                                                                                              | Proxy must never forward raw upstream OAuth tokens downstream; must inject/validate `MCP-Protocol-Version`                                                                                                              |
| **`2025-11-25`**  | Soft-deprecated `includeContext` values `thisServer`/`allServers` (requiring `sampling.context` sub-capability); required HTTP 403 on invalid `Origin`; URL-mode elicitation (`SEP-1036`); JSON Schema 2020-12 default (`SEP-1613`)                                                                                                                                                                                                                                                       | Directly drives `#28639` (`includeContext` revision gating) and schema validation behavior                                                                                                                              |
| **`2026-07-28`**  | **Stateless redesign**: removed `initialize`/`notifications/initialized` handshake (`SEP-2575`), added `server/discover`, removed `Mcp-Session-Id` from Streamable HTTP (`SEP-2567`), replaced HTTP GET/resource subscriptions with `subscriptions/listen`, added **Multi Round-Trip Requests (`MRTR`, `resultType: "input_required"`, `SEP-2322`)**, moved tasks to `io.modelcontextprotocol/tasks` extension (`SEP-2663`), and **deprecated Roots, Sampling, and Logging (`SEP-2577`)** | Major architectural shift: `mcpx` must probe `server/discover` before falling back to `2025-11-25` `initialize`, propagate `_meta` per-request protocol headers, and pass through `MRTR` `input_required` continuations |

## 3. Design Trade-Offs & Failure Modes

- **Unix Socket Probe Races (`#28244`, `#28329`)**: When multiple CLI invocations race to auto-start the daemon, naive `stat()` + `dial()` checks can spawn duplicate daemons or fail transiently while the socket binds. **Mitigation**: Acquire an `flock` lockfile around daemon startup and use bounded exponential-backoff dial probes with readiness handshakes.
- **Exclusive Lease Starvation & Orphan Recovery (`#27235`)**: If a client holding an exclusive browser/debugger lease crashes without closing cleanly, the downstream server can remain locked indefinitely. **Mitigation**: Bind lease lifetime to the client's Unix socket EOF plus a bounded heartbeat/TTL, and supervise downstream restarts cleanly.
- **Code Mode Sandboxing**: Executing LLM-generated TypeScript snippets inside the multiplexer requires strict isolation (V8 isolate / Deno permissions / zero host filesystem or ambient env access) and deterministic dry-run schema composition (`#27206`) so scripts cannot exfiltrate tokens from sibling MCP servers.
- **Token Passthrough & Confused Deputy**: Under MCP `2025-06-18`+ security rules, a gateway/multiplexer MUST NOT blindly forward an incoming bearer token to downstream servers with different audiences (RFC 8707).

## 4. State of the Art & Prior Art

- **ToolHive / MetaMCP / MCP Gateways**: Container-centric gateways emphasize multi-tenant Kubernetes isolation and OAuth brokering, whereas `mcpx` optimizes for ultra-low-latency local developer/agent workflows over Unix sockets with exclusive leases and Code Mode scriptability.
- **Go Runtime Fit**: Go's goroutine scheduler (`GMP`) handles hundreds of concurrent stdio pipes and HTTP streams cleanly with low memory overhead; keeping `CGO_ENABLED=0` avoids `cgo` cross-compilation friction (see [`go-126-to-127-2026-green-tea-gc-30pct-faster-cgo-encoding-json-v2-crypto-mldsa-and-small-alloc-paths-vs-rust-and-zig-for-fleet-and-id-2026.md`](../languages-apps-runtimes/go-126-to-127-2026-green-tea-gc-30pct-faster-cgo-encoding-json-v2-crypto-mldsa-and-small-alloc-paths-vs-rust-and-zig-for-fleet-and-id-2026.md)).

## 5. Concrete Relevance to `developing-today/code`

- Lives in `pkgs/mcpx/` (pinned Go `1.27.4` in CI; sandbox VM has `go 1.24.3`).
- Active draft PRs: `#28639` (`includeContext` revision gating), `#28244`/`#28329` (socket probe timing), `#27235` (supervisor recovery), and `#27206` (composed dry-run schemas).
- **Next Architectural Step**: Implement dual-era negotiation (`server/discover` for `2026-07-28` stateless servers with fallback to `initialize` for `2025-11-25` and earlier) and handle `resultType: "input_required"` (MRTR) transparently in both raw tool forwarding and Code Mode.

## 6. Verification & Evidence Classification

- **Verified Facts**: MCP `2025-03-26`, `2025-06-18`, `2025-11-25`, and `2026-07-28` changelogs confirmed from official `modelcontextprotocol.io` and OWASP MCP security guidance (including `SEP-2575` stateless protocol, `SEP-2567` session removal, `SEP-2322` MRTR, `SEP-2577` Roots/Sampling/Logging deprecation, and `2025-11-25` `includeContext` sub-capability gating).
- **Speculation / Open Questions**: Adoption velocity of `2026-07-28` stateless servers across third-party MCP ecosystems during 2027 (dual-mode fallback will remain necessary for the foreseeable future).

## 7. Primary Sources & Citations

- Model Context Protocol Specification `2026-07-28` Changelog: https://modelcontextprotocol.io/specification/2026-07-28/changelog
- MCP `SEP-2596`: Specification Feature Lifecycle and Deprecation Policy (April 2026): https://modelcontextprotocol.io/seps/2596-spec-feature-lifecycle-and-deprecation
- OWASP MCP Top 10 Security Guidance — _What's New_ (Nov 2026): https://microsoft.github.io/mcp-azure-security-guide/whats-new/
- MCP Client Capability Matrix (`2024-11-05` through `2026-07-28`): https://modelcontextprotocol.info/docs/clients/

## Change log

- r1 (2026-12-20): Active baseline entry created.
- r2 (2026-12-21): Upgraded to `Deep Research Complete` in Lane 3 Batch 007 with full MCP `2024-11-05`..`2026-07-28` revision matrix (`SEP-2575`, `SEP-2567`, `SEP-2322`, `SEP-2577`), lease/socket failure modes, and security boundaries.
