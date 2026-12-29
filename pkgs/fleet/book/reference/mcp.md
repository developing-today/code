# fleet mcp

`fleet mcp serve` registers fleet into mcpx and forwards to it (design
#10393, slice S1). `fleet mcp serve --standalone` runs fleet itself as a
basic MCP server over stdio (design #10405, slices S1 and S2). Both are in
the full build only; `fleet-serve` and `fleet-connect` answer with the
usual stub (exit 69).

## fleet mcp serve

```
fleet mcp serve [--mcpx-endpoint <endpoint>]
fleet mcp serve --standalone [--attach-id <endpoint>] [--attach-mcpx <endpoint>]
```

**The default mode.** Without `--standalone`, `fleet mcp serve` does three
things:

1. **Finds mcpx** through the installed `mcpx` CLI, in pass 1's order:
   `--mcpx-endpoint`, then the `[mcpx]` `endpoint` setting, then
   `FLEET_MCPX_ENDPOINT`. The first one set is handed to mcpx as
   `MCPX_DAEMON_ENDPOINT`; with none set, mcpx resolves its own local
   daemon (starting it if needed) or its own `daemon.endpoint`.
2. **Registers fleet** with `mcpx servers add --scope user`, live. The
   entry runs this binary as `fleet mcp serve --standalone` with no
   attachments, so mcpx's fleet upstream never points back at mcpx. The
   namespace is `fleet`; when another entry holds it, `fleet_<hostname>`
   (characters outside `[A-Za-z0-9_$]` become `_`), then
   `fleet_<hostname>_1`, `_2`. An entry fleet did not register is never
   overwritten. Registration is idempotent: an entry fleet registered
   before (same binary name, arguments `mcp serve --standalone`) is left
   alone, or re-pointed with `--replace` when the binary moved. The
   receipt on stderr names the namespace.
3. **Becomes `mcpx serve`**, mcpx's stdio shim to its `/mcp`, so the host
   sees mcpx's surface (code mode by default) with fleet inside it.

When mcpx cannot be reached (not installed, or `mcpx --json servers list`
fails) the command exits 69 with a message naming `--standalone`; there is
no silent fallback to the standalone server. `--attach-*` needs
`--standalone`, and `--mcpx-endpoint` is refused with it.

**Transport.** With `--standalone`, the server speaks newline-delimited
JSON-RPC 2.0 on stdin and stdout: one message per line. The server answers `initialize`, `ping`, `tools/list`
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
or config rules out is never listed. Without an attach the list does not
change while the server runs, so it never sends
`notifications/tools/list_changed`.

**Calls.** Every fleet tool takes `{"args": [string, ...]}` — the arguments
after `fleet <domain> <verb>`. A call runs the same binary under the
same invocation name as a child process with stdin closed and returns
its stdout, then its stderr (prefixed `stderr:`), as text content. A
non-zero exit sets `isError` and adds `exit status: N`. An unknown tool
name or a non-string argument is a `-32602` error. Pass `["--help"]`
for a command's usage.

**Attach at start.** `--attach-id <endpoint>` and `--attach-mcpx
<endpoint>` each connect once at start to another MCP server and add its
tools to the list as `id_<tool>` and `mcpx_<tool>`. The endpoint is a
command that speaks MCP on its stdin and stdout, such as `mcpx serve`;
it runs under `sh -c`, and its stderr goes to the server's stderr. Each
flag may repeat: a second attach under an alias in use becomes `mcpx_1`,
then `mcpx_2`. A call to an attached tool is forwarded with its
arguments as given (each attached tool keeps its own `inputSchema`), and
the upstream's result or JSON-RPC error comes back unchanged. An attach
that fails at start (the command exits, `initialize` is refused, answers
a protocol revision fleet does not speak or takes more than 30 seconds,
or the first `tools/list` fails) stops the server with exit 69 naming the
alias. An option where the endpoint should be is a usage error. Each
command endpoint runs in its own
process group, which gets SIGTERM and then SIGKILL when the server
exits. Requests are served one at a time, so a slow upstream call holds
the next request until it answers or times out (30 minutes).

**HTTP endpoints.** An endpoint that starts with `http://` or `https://`
is an MCP server reached over Streamable HTTP rather than a command.
Each message is a `POST` of one JSON-RPC message; the answer may be a
JSON body or an SSE stream, and a `notifications/tools/list_changed` in
that stream counts as the upstream's own notification. The
`Mcp-Session-Id` the server returns on `initialize` goes on every later
message with the agreed `MCP-Protocol-Version`, and the session is ended
with `DELETE` when the server exits. An answer that is not 2xx fails the
request, and a 404 to a message that carried the session means the
server ended it, so that upstream loses its tools. Certificates are
checked against the platform's roots. Not yet: the optional `GET` stream
for notifications the server starts on its own, and authorization
headers. A build without the `mcp-http` feature refuses an HTTP endpoint
at attach with exit 69.

**Refresh.** With an attach, three things re-read `tools/list` from the
upstreams attached at start: an upstream's own
`notifications/tools/list_changed`, a call to the `fleet_mcp_refresh`
tool (listed only when something is attached; it takes no arguments and answers with a line
per upstream and `list changed` or `list unchanged`), and SIGHUP. The
merged list, sorted by name, is compared with the last one, and the
client gets one `notifications/tools/list_changed` only when it changed,
never before it has sent `notifications/initialized`. Refresh never
attaches a new server, whatever config says by then. Each upstream's
last successful list is kept on its own: one whose list cannot be read
keeps its previous tools, one that exits loses them, and the client is
told.

**Not yet.** The `socket`, `url` and `off` registration targets
(`mcp.register`, #10393 D1), registering fleet on an attached upstream,
and a loopback HTTP transport.

## Operational schedules

`fleet mcp serve` runs on demand and refreshes upstream tool lists on
`notifications/tools/list_changed`, `fleet_mcp_refresh`, or `SIGHUP` rather
than on a background timer. Fleet-wide recurring schedules across Muse cron,
OpenCode and laptop systemd timers, GitHub Actions workflows, and Cloudflare
Workers are cataloged in the
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md).
