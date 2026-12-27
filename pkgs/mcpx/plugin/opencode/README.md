# OpenCode V2 adapter

This directory contains the packaged OpenCode V2 integration. Its entrypoint is
`v2/index.ts`; the repository profile at
`.opencode/v2-profile/plugins/mcpx-session-v2/` re-exports that entrypoint, so
there is one implementation source.

The V1 mcpx adapter (`mcpx-session.ts`, `mcpx-tui.tsx`, and `mcpx/`) and the
root `.opencode/plugin/` mirror were retired by PR #19876. The V2 profile is
the supported native integration. For its verified API, options and lifecycle,
see [`pkgs/mcpx/docs/opencode-plugin-v2.md`](../../docs/opencode-plugin-v2.md).

## Verification

From the repository root, the pinned V2 CLI load check is:

```sh
node --test .opencode/scripts/mcpx-v2-cli.test.mjs
```

From `pkgs/mcpx`, the V2 adapter and shared core tests are:

```sh
bun test plugin/opencode/v2/ plugin/core/
```

## Configuration

Read in this order: **plugin option, then environment variable, then default.**

This generated table lists options consumed by the supported V2 adapter.

<!-- BEGIN GENERATED: settings.Registry() plugin.*, plus the two daemon options; `go test ./internal/settings -run TestThePluginReadmeListsEveryOption -update` -->

| option | variable | default | effect |
| --- | --- | --- | --- |
| `endpoint` | `MCPX_DAEMON_ENDPOINT`, `MCPX_ENDPOINT` | — | a daemon named outright: `http://host:port` or `unix:///path`. Stops the ladder. |
| `socket` | `MCPX_SOCKET` | — | a socket named outright. Stops the ladder. |
| `bin` | `MCPX_PLUGIN_BIN` | `mcpx` | the executable the plugin invokes. |
| `binArgs` | `MCPX_PLUGIN_BIN_ARGS` | — | arguments put in front of every plugin invocation of mcpx. |
| `backend` | `MCPX_PLUGIN_BACKEND` | `auto` | whether the plugin talks to the daemon or spawns the binary. |
| `discoveryRetry` | `MCPX_PLUGIN_DISCOVERY_RETRY` | `1m0s` | how long the plugin waits before looking for mcpx again. |
| `toolTiming` | `MCPX_PLUGIN_TOOL_TIMING` | `false` | write every tool outcome into mcpx's log. |
| `instructions` | `MCPX_PLUGIN_INSTRUCTIONS` | `false` | add mcpx usage guidance to the system prompt. |
| `tools` | `MCPX_PLUGIN_TOOLS` | `false` | expose mcpx itself as tools the model can call. |
| `remember` | `MCPX_PLUGIN_REMEMBER` | `session` | how long a chosen daemon stays chosen. |
| `annotate` | `MCPX_PLUGIN_ANNOTATE` | `true` | add mcpx's own notes to a tool result. |
| `daemonTools` | `MCPX_PLUGIN_DAEMON_TOOLS` | `auto` | offer the tools that list and choose between daemons. |
| `pinnedEndpoint` | `MCPX_PLUGIN_PINNED_ENDPOINT` | `false` | refuse daemon selection for a surface-bound session. |
| `disabledTools` | `MCPX_PLUGIN_DISABLED_TOOLS` | — | model-facing mcpx tools hidden from every session. |

<!-- END GENERATED -->

## Nightly CI schedule

This plugin is tested on main by two scheduled workflows inventoried in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
under Surface 4:

- [`.github/workflows/mcpx-test.yml`](../../../../.github/workflows/mcpx-test.yml):
  runs the `plugin-ts` job (`10 min` timeout) in `pkgs/mcpx/plugin/opencode` nightly
  at `17 7 * * *` (`07:17 UTC`) and on `workflow_dispatch`.
- [`.github/workflows/mcpx.yml`](../../../../.github/workflows/mcpx.yml):
  runs `plugin-sync` (`30 min`), `test` (`30 min`), and `plugin` (`15 min`,
  `bun test plugin/opencode/v2/`) nightly at `23 3 * * *` (`03:23 UTC`), on `push`,
  and on `workflow_dispatch`.
