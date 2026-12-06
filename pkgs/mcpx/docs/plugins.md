# Plugins

"Plugin" means two different things in this project, and every page in this
set says which one it means:

| meaning                                                          | direction          | exists today                                        |
| ---------------------------------------------------------------- | ------------------ | --------------------------------------------------- |
| **harness plugin**: code that plugs mcpx _into_ an agent harness | a consumer of mcpx | yes: the opencode plugin, under `plugin/opencode/`  |
| **mcpx plugin**: an extension _of_ mcpx itself                   | extends mcpx       | no: there is no plugin concept in the daemon at all |

Nearly everything below is about the first meaning. The second gets a short
status section at the end of the first section, and stays a stub until the
extensibility work that designs it lands.

## Plugins

### Harness plugins: mcpx inside your agent

A harness plugin is **optional**. Any harness with a shell can use mcpx
through `AGENTS.md` alone: the agent runs `mcpx` commands, and mcpx needs
nothing from the harness to answer them. What the harness cannot give that
way is _identity_ — and identity is what the plugin adds:

- **the session id**, so `session`-scoped servers persist across commands
  and two agents running at once lease separate server processes instead of
  corrupting one shared browser;
- **the socket fast path**: about 0.17 ms per call over the daemon's unix
  socket, against about 23 ms for spawning the binary — which is why the
  plugin also means **no `mcpx` on `PATH` is required** for any of it (the
  one exception is rung 4 of daemon discovery, below, a last fallback that
  runs the binary only when one exists);
- **optional extras**: tools offered to the model, a system-prompt line, tool
  timing records, and a picker for choosing between daemons.

Hosts that only speak MCP need no plugin at all: point them at
`mcpx serve --transport stdio` or the daemon's `/mcp` endpoint and mcpx is
just an MCP server to them. Session scoping still works there, but it is
mcpx's own transport session — a stable per-process key (`mcp-<pid>` for a
stdio server) — not the harness's session. What those hosts do not get is
_harness-session identity_: nothing ties the MCP connection to the agent
session that spawned it, so two agents sharing one MCP server process
share its session scope too. That identity is the trade the plugin exists
to provide.

### mcpx plugins: extending mcpx

Not built. There is no plugin concept in the daemon: no loading, no hooks,
no extension API. The design space — Go, binary, script or remote plugins,
hooks, variables — is tracked by the extensibility issues on the repository
(#80, #82, #83 in the original numbering; see the issue for this page,
#1855). Until that work lands, the ways to extend what mcpx can reach are
the built-in ones: a command-line program becomes tools through an adapter,
an OpenAPI document becomes tools through `mcpx api`, and a saved script or
recipe runs by name. This section stays a stub so the word "plugin" is
never left ambiguous: if a page does not say "mcpx plugin", it means the
harness kind.

## Plugin compatibility

The shipped native harness plugin is OpenCode V2 only. The V1 mcpx plugin and
its deployed copy were retired in PR #19876; V1 users can still use mcpx over
MCP stdio or the shell instructions, but receive no native session adapter.

| harness      | native mcpx plugin   | how mcpx reaches it                 | session identity                                                   | source                                                            |
| ------------ | -------------------- | ----------------------------------- | ------------------------------------------------------------------ | ----------------------------------------------------------------- |
| OpenCode V1  | retired              | shell + `AGENTS.md` or MCP stdio    | no native plugin session injection                                 | retirement: #2841 / PR #19876                                     |
| OpenCode V2  | yes, profile adapter | native plugin, shell, or MCP stdio  | session hook and session environment API                           | [V2 plugin guide](opencode-plugin-v2.md); `.opencode/v2-profile/` |
| Codex        | no                   | MCP stdio or remote Streamable HTTP | no session id documented in request `_meta`                        | [Codex adapter](../docs/adapters/codex.md)                                |
| Claude Code  | no                   | MCP stdio or remote Streamable HTTP | no session id in MCP calls; stdio uses mcpx's per-process identity | [Claude Code adapter](../docs/adapters/claude-code.md)                    |
| Pi           | no                   | MCP stdio or Streamable HTTP        | no session id documented in request `_meta`                        | [Pi adapter](../docs/adapters/pi.md)                                      |
| Manus        | no                   | remote MCP only                     | no session id documented in request `_meta`                        | [Manus adapter](../docs/adapters/manus.md)                                |
| Any MCP host | not needed           | `/mcp` or stdio                     | mcpx derives a transport session (`mcp-<pid>` for stdio)           | `internal/cli/serve.go`                                           |

The portable daemon client remains in `plugin/core/`. It uses Bun's Unix-socket
`fetch` when available and Node's `http` socket path otherwise; a harness can
also set `MCPX_DAEMON_ENDPOINT` to use a URL endpoint.

## Plugin interface and config

There are two interfaces — plugin to harness, and plugin to daemon — and
one configuration surface.

### Plugin to harness

The supported OpenCode adapter is the V2 plugin in
`pkgs/mcpx/plugin/opencode/v2/`, loaded by
`.opencode/v2-profile/plugins/mcpx-session-v2/`.

- `session.hook("context")` supplies the caller session id; the adapter sends
  the required session environment through OpenCode's session environment API.
- `tool.transform` registers the namespaced mcpx tools and
  `tool.hook("execute.after")` records outcomes.
- `ctx.generate.text` answers broker sampling requests when the host supports
  it and the explicit provider path is selected.
- `mcpx_daemon_pick` presents daemon selection through the permission/tool
  surface supported by the V2 server plugin.

There is no V1 mcpx plugin entrypoint or TUI plugin to install. For setup and
configuration, use [the V2 plugin guide](opencode-plugin-v2.md).

### Plugin to daemon

The portable core, `plugin/core/daemon.ts`, imports nothing from
opencode. Its `DaemonClient` / `connect()` finds a daemon by walking a
ladder and stopping at the first answer (full design:
[plugin-discovery.md](plugin-discovery.md)):

| #   | rung                                                               | applies when                                                                                                                                                                                                                                                                                            |
| --- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0   | an `endpoint` or `socket` named outright, by option or environment | configured, or remote — and it never falls back to a local daemon                                                                                                                                                                                                                                       |
| 1   | the choice remembered for this directory, still answering          | every session after the first                                                                                                                                                                                                                                                                           |
| 2   | the `daemon-*.json` info files the daemon publishes                | **the usual case; no binary needed**                                                                                                                                                                                                                                                                    |
| 3   | `GET /v1/resolve` against any live daemon                          | two or more candidates                                                                                                                                                                                                                                                                                  |
| 4   | spawn `mcpx --json status`                                         | a binary exists and the daemons are too old for rung 3 — the only rung that runs the binary. `backend: v1` does **not** suppress this spawn: the backend guard governs the tool-execution fallback, and discovery still spawns when no daemon is discoverable. Only `bin: ""` forbids spawning outright |
| 5   | ask the user (toast, picker, or `mcpx_daemon_select`)              | still ambiguous, and someone is there                                                                                                                                                                                                                                                                   |
| 6   | the best candidate, with a warning                                 | headless, or unanswered — the ladder never fails just because there are two                                                                                                                                                                                                                             |

`connect` returns `{ client: undefined }` rather than throwing: a plugin
that fails to load because mcpx is not running has broken the editor for a
tool the user may not even be using.

### For authors of plugins for other harnesses

The core is harness-free on purpose; an adapter per harness supplies the
rest. What an adapter must provide (`docs/opencode-plugin.md` §5):

1. a directory, to resolve which daemon;
2. a session identifier, to attribute and route;
3. somewhere to put environment variables, or a way to wrap tool calls;
4. a hook after a tool call, if timings are wanted;
5. a way to show a line of text, if ambiguity is to be reported;
6. optionally, a way to ask a question and a way to run a model.

Only (1) and (2) are required. Everything else degrades.

### Configuration

Precedence is **plugin option > environment variable > default**. Options
reach the plugin only when it is named in the opencode config as a
two-element array — a plugin merely dropped into the `plugin/` directory
gets no options, so the environment variables are the way to configure a
drop-in installation (see [opencode v1 plugin](#opencode-v2-plugin-supported)).

The table below is derived from **one declared list**: the registry's
`plugin.*` settings, declared in `internal/settings/plugin.go`
(`pluginSettings()`), which is also what `mcpx settings` reports and what
the settings tests pin against the plugin's sources in both directions.
The two options that are not settings — `endpoint` and `socket`, which name
a daemon rather than tune the plugin, and are read before any settings
exist — are declared alongside the table, not in the registry. If an option
is missing from this table, that is a bug in the table's source list, not
a detail to fix in the table: `discoveryRetry` went missing from the
plugin README's hand-maintained table exactly that way.

| option                                | variable                                | default   | effect                                                                                                                                                                                                                                                                                         |
| ------------------------------------- | --------------------------------------- | --------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `endpoint` _(not a setting)_          | `MCPX_DAEMON_ENDPOINT`, `MCPX_ENDPOINT` | —         | a daemon named outright: `http://host:port` or `unix:///path`. Stops the ladder.                                                                                                                                                                                                               |
| `socket` _(not a setting)_            | `MCPX_SOCKET`                           | —         | a socket named outright. Stops the ladder.                                                                                                                                                                                                                                                     |
| `bin`                                 | `MCPX_PLUGIN_BIN`                       | `mcpx`    | the binary for rung 4. `""` forbids spawning anything.                                                                                                                                                                                                                                         |
| `binArgs`                             | `MCPX_PLUGIN_BIN_ARGS`                  | —         | arguments put in front of every plugin invocation of mcpx (the case this exists for is `--config` or `--profile`).                                                                                                                                                                             |
| `backend`                             | `MCPX_PLUGIN_BACKEND`                   | `auto`    | `auto` prefers the socket and spawns only as a fallback; `v1` refuses the spawn fallback for tool execution (discovery may still spawn when no daemon is discoverable — `bin: ""` is the way to forbid spawning entirely); `cli` never uses the socket.                                        |
| `discoveryRetry` _(environment only)_ | `MCPX_PLUGIN_DISCOVERY_RETRY`           | `60s`     | how long the plugin waits before looking for mcpx again after a failed lookup, so an editor without mcpx does not pay for a failed spawn on every keystroke. Declared in the registry, but the adapter reads it from the environment only — passing it as a plugin option is silently ignored. |
| `toolTiming`                          | `MCPX_PLUGIN_TOOL_TIMING`               | off       | record opencode's tool timings into mcpx's log, so one `mcpx stats` covers both.                                                                                                                                                                                                               |
| `instructions`                        | `MCPX_PLUGIN_INSTRUCTIONS`              | off       | add mcpx usage guidance to the system prompt.                                                                                                                                                                                                                                                  |
| `tools`                               | `MCPX_PLUGIN_TOOLS`                     | off       | offer `mcpx_discover`, `mcpx_exec` and `mcpx_observe` as tools the model can call.                                                                                                                                                                                                             |
| `remember`                            | `MCPX_PLUGIN_REMEMBER`                  | `session` | how long a chosen daemon stays chosen: `session`, `until-gone`, `indefinite`.                                                                                                                                                                                                                  |
| `annotate`                            | `MCPX_PLUGIN_ANNOTATE`                  | on        | add one line to each mcpx tool result naming the daemon that answered, when more than one matched.                                                                                                                                                                                             |
| `daemonTools`                         | `MCPX_PLUGIN_DAEMON_TOOLS`              | `auto`    | offer `mcpx_daemon_status`, `mcpx_daemon_select` and `mcpx_daemon_forget`. `auto` offers them when `tools` is on, or when discovery found more than one daemon.                                                                                                                                |
| `pinnedEndpoint`                      | `MCPX_PLUGIN_PINNED_ENDPOINT`           | off       | refuse daemon selection for a surface-bound session.                                                                                                                                                                                                                                           |

`MCPX_STATE_DIR` and `XDG_STATE_HOME` are read too, because that is where
the daemon publishes its info files and where the remembered choice is
kept. They are mcpx's variables, not the plugin's. The full configuration
reference is [configuration.md](configuration.md).

## OpenCode V2 plugin (supported)

The V1 OpenCode adapter was retired by PR #19876. The repository's root
configuration selects the V2 profile adapter, which re-exports the packaged
implementation from `pkgs/mcpx/plugin/opencode/v2/index.ts`. The adapter keeps
session identity, daemon discovery, tool registration, permissions, sampling,
and tool timing inside the V2 plugin contract.

Read [opencode-plugin-v2.md](opencode-plugin-v2.md) for the verified API and
implementation map. The focused checks are `bun test plugin/opencode/v2/`
from `pkgs/mcpx` and `node --test .opencode/scripts/mcpx-v2-cli.test.mjs` from
the repository root. The V2 load test starts the pinned CLI and checks that
mcpx is enabled in the profile.

## vibeMcp

Placeholder: what "vibeMcp" means is an open question for the user
(open question 1 on #1855) — this anchor holds the name, and no
meaning is guessed here until the user answers.
