# fleet mcp

`fleet mcp serve --standalone` runs fleet itself as a basic MCP server
over stdio (design #10405, slice S1). It is in the full build only;
`fleet-serve` and `fleet-connect` answer with the usual stub (exit 69).

## fleet mcp serve

```
fleet mcp serve --standalone
```

**Transport.** Newline-delimited JSON-RPC 2.0 on stdin and stdout: one
message per line. The server answers `initialize`, `ping`, `tools/list`
and `tools/call`; notifications get no reply, any other method is
`-32601`, and a line that is not JSON is `-32700`. It exits 0 at end of
input. `initialize` echoes a protocol revision it speaks
(`2025-06-18`, `2025-03-26`, `2024-11-05`) or answers with the newest,
and declares `tools.listChanged: true`.

**Tools.** The list is generated from the registry's effective set for
this invocation: every domain that `fleet capabilities` reports as
available, except `mcp` itself, contributes one tool per command in its
inventory, named `fleet_<domain>_<verb>` with hyphens folded to
underscores (`fleet_dispatch_test_scan`). A domain with no command list
is one tool, `fleet_<domain>`. A domain the build, the invocation name
or config rules out is never listed. The list does not change while the
server runs, so it never sends `notifications/tools/list_changed`.

**Calls.** Every tool takes `{"args": [string, ...]}` — the arguments
after `fleet <domain> <verb>`. A call runs the same binary under the
same invocation name as a child process with stdin closed and returns
its stdout, then its stderr (prefixed `stderr:`), as text content. A
non-zero exit sets `isError` and adds `exit status: N`. An unknown tool
name or a non-string argument is a `-32602` error. Pass `["--help"]`
for a command's usage.

**The default mode.** Without `--standalone`, `fleet mcp serve` is the
mode that registers fleet into mcpx and forwards. That mode is a later
slice, so today it exits 69 with a message naming `--standalone`; there
is no silent fallback to the standalone server.

**Not yet.** `--attach-id`, `--attach-mcpx`, the `fleet_mcp_refresh`
tool and SIGHUP refresh (slice S2), and a loopback HTTP transport.
