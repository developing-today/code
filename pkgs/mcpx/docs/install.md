# Install

> **Prerequisites, before the table:** a JavaScript runtime — deno
> (recommended; it is the only runtime where typechecking works), bun,
> or node 22.6 or later — unless you install with nix or the container,
> which bring their own. `git` is recommended (without it, the `repo`
> and `worktree` scopes degrade to the working directory). macOS or
> Linux; on Windows, use WSL. When you are done: `mcpx doctor`.

---

## Channels

The [0.1.0 release](https://github.com/developing-today/code/releases/tag/mcpx/v0.1.0)
contains archives for Linux x86-64, Linux ARM64 and macOS ARM64, plus
`SHA256SUMS`. Pick the channel that fits how you operate the daemon.

| Channel             | Command                                                                                                                                 | Status                                                                                                                                                                                                                                                        |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| nix                 | `nix run github:developing-today/code#mcpx -- ls` to try it; `nix profile install github:developing-today/code#mcpx` to keep it         | **Available** — the flake builds `pkgs/mcpx/package.nix` and exposes it as an app; the wrapper puts `git`, `deno`, `bun` and `node` on `PATH`, so a nix install is complete with no other prerequisites                                                       |
| container           | From the repository root, run `nix build .#packages.x86_64-linux.mcpx-container && docker load < result`.                               | Build the image locally with Bun as its runtime. See [the container chapter](./container.md) for image contents.                                                                                                                                              |
| OpenCode V2 adapter | Use the repository's `.opencode/v2-profile/plugins/mcpx-session-v2/` adapter and its package source in `pkgs/mcpx/plugin/opencode/v2/`. | **Available** in the repository profile. The standalone V1 plugin and its manual-copy instructions were retired by PR #19876; see [the V2 plugin guide](./opencode-plugin-v2.md).                                                                             |
| shell installer     | Download the script and run the [versioned install](#install-a-release) below.                                                          | Downloads the matching release archive, verifies its checksum and installs the binary. Supply Deno, Bun or Node for `run` and `exec`.                                                                                                                         |
| agent prompt        | a prompt you paste to your agent, with the `llms.txt` URL                                                                               | Not yet                                                                                                                                                                                                                                                       |
| pwsh (install.ps1)  | `irm <short>/install.ps1 \| iex`                                                                                                        | **Blocked** — mcpx does not build for Windows today; WSL is the Windows answer                                                                                                                                                                                |
| rpm / deb           | `dnf install ./mcpx-<version>.rpm`                                                                                                      | Not yet                                                                                                                                                                                                                                                       |
| flatpak             | —                                                                                                                                       | Not recommended (decided in the release design, #1881)                                                                                                                                                                                                        |
| pkg                 | —                                                                                                                                       | Not yet — and still an open question: macOS `.pkg`, FreeBSD `pkg`, or Homebrew                                                                                                                                                                                |
| docker (published)  | `docker run --rm ghcr.io/developing-today/code/mcpx:0.1.0 --version`                                                                    | The [registry package](https://github.com/orgs/developing-today/packages/container/code%2Fmcpx) has the `0.1.0` and `latest` tags. The [publish run](https://github.com/developing-today/code/actions/runs/43886854966) built the image and pushed both tags. |

Nix caveats, stated plainly: the flake is a large monorepo flake, so
installing one package from it fetches and evaluates a lot (the cost
from a cold machine is unmeasured — an open question on #1878), and
`x86_64-darwin` is excluded; aarch64-darwin, x86_64-linux and
aarch64-linux are the supported systems.

## Install a release

Download the [installer at this revision](https://github.com/developing-today/code/blob/d24c19c6e0654f2466fc98bc86e3dacb786f5067/pkgs/mcpx/scripts/install.sh).
Run the following commands in a temporary directory. The first selects the script,
the second selects the release, and the last reads back the installed version.

```sh
curl -fsSLo install-mcpx.sh https://raw.githubusercontent.com/developing-today/code/d24c19c6e0654f2466fc98bc86e3dacb786f5067/pkgs/mcpx/scripts/install.sh
MCPX_VERSION=0.1.0 sh ./install-mcpx.sh
"$HOME/.local/bin/mcpx" --version
```

For a per-host binary, pass `--system` to the script. It requests elevated
privileges for the copy into `/usr/local/bin` if needed. Set `MCPX_PREFIX`
to select another installation directory. Omit `MCPX_VERSION` to let the
script look for the latest stable MCPX release.

## Install as

Choose how the daemon runs once the binary is installed.

| Mode                                       | What to do                                                                                                                                                                                                                                            | Status                                                                                                                                                                             |
| ------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Just run the binary                        | Nothing. Any command that needs the daemon starts one (`daemon.autostart`, default true), and an auto-started daemon exits after 4 hours idle (`autostart.idleExit`)                                                                                  | Shipped                                                                                                                                                                            |
| Per-user                                   | Binary in `~/.local/bin`. Configuration in `~/.config/mcpx/config.json`.                                                                                                                                                                              | The installer uses this binary directory by default.                                                                                                                               |
| Per-host                                   | Binary in `/usr/local/bin`. Configuration in `/etc/mcpx/config.json`, the last location on the search path.                                                                                                                                           | The installer accepts `--system`.                                                                                                                                                  |
| Local host (a daemon other machines reach) | `mcpx daemon --address <ip> --port <n>` on that host; clients set `daemon.endpoint` / `MCPX_DAEMON_ENDPOINT` — a client with an endpoint set never autostarts a local daemon. Remember: the API is unauthenticated, the network is the access control | Shipped                                                                                                                                                                            |
| Persistent daemon                          | `mcpx daemon` (foreground) or `mcpx daemon --detached`; a deliberately started daemon's `daemon.idleExit` defaults to `0` — it never idle-exits                                                                                                       | Shipped                                                                                                                                                                            |
| System service                             | Import the appropriate [MCPX Nix module](https://github.com/developing-today/code/tree/d24c19c6e0654f2466fc98bc86e3dacb786f5067/pkgs/mcpx/modules) and enable `services.mcpx`.                                                                        | The NixOS module provides a systemd user unit. Home Manager supports a systemd user unit on Linux and a launchd user agent on macOS. The shell installer installs the binary only. |
| Fallback: no daemon                        | Set `daemon.inline` true: servers run inside each command process. Slower, nothing pooled, nothing shared                                                                                                                                             | Shipped, last resort                                                                                                                                                               |

## Verify

```sh
mcpx doctor
```

`doctor` checks the runtime, git, the configuration chain, whether
every configured server's command is actually installed, and the
daemon — and each failed check says what to do about it.

Then: [the quick start](./quick-start.md).

## Connect OpenCode V2

From the root of an OpenCode project, run:

```sh
mcpx install opencode
```

This updates the effective project config: an existing
`.opencode/opencode.jsonc` or `.opencode/opencode.json` first, then a root
`opencode.jsonc` or `opencode.json`. If neither exists, it creates root
`opencode.jsonc`. OpenCode then starts `mcpx serve` as a local stdio MCP
server and exposes mcpx's tools directly. The executable must be available
on OpenCode's `PATH`.
See [OpenCode's MCP server configuration](https://opencode.ai/docs/mcp-servers/).

The command preserves existing JSONC comments, reports an unchanged entry as
already installed, and refuses to replace a different `mcp.servers.mcpx`
definition. The first mcpx definition in the precedence order above governs,
including entries inherited from a lower project config: an identical entry
leaves every file unchanged, and a conflicting entry is refused. An entry in a
higher project config takes precedence over any lower definition.
It installs the MCP tool surface only; plugin files and session
identity setup remain separate.

### Unregister the OpenCode tool surface

```sh
mcpx uninstall opencode
```

From the same project root, this removes only the first effective
`mcp.servers.mcpx` definition in the precedence order above, and only when it
exactly matches the local definition installed by `mcpx install opencode`
(`type: "local"`, `command: ["mcpx", "serve"]`, `codemode: false`). Additional
fields or changed values are customized entries: the command refuses them
without editing the file. An absent registration is a no-op and does not
create a config file. Duplicate keys in the edited config path are refused
rather than guessing which entry belongs to mcpx.

Unrelated settings, other servers, JSONC comments and file permissions remain;
empty `mcp`/`servers` objects and the config file itself are retained. Only one
file is edited per invocation. A lower-precedence definition may become
effective after removal; it is **not** silently removed or disabled. Review
such layered registrations separately. This does not delete the binary,
plugins, sessions, instructions or services, or stop a running process.

## Connect Claude Code

From the root of a project, run:

```sh
mcpx install claude
```

This updates the project `.mcp.json` (creating it if absent), adding
`mcpServers.mcpx` as a local stdio server: `command: "mcpx"` with
`args: ["serve", "--transport", "stdio"]`, so Claude Code starts
`mcpx serve --transport stdio` and exposes mcpx's tools directly. The
executable must be available on Claude Code's `PATH`.

`.mcp.json` is strict JSON (not JSONC): comments and trailing commas are
rejected as malformed. An identical existing entry is a no-op and leaves the
file byte-for-byte unchanged; a different `mcpServers.mcpx` entry is refused
and never overwritten. When the file does change, it is rewritten in one
canonical form — two-space indent, `encoding/json` key order, trailing
newline — with all unrelated content (other servers, other top-level keys)
preserved. It installs the MCP tool surface only; plugin files and session
identity setup remain separate.

### Unregister the Claude Code tool surface

```sh
mcpx uninstall claude
```

From the same project root, this removes only the exact `mcpServers.mcpx`
entry written by `mcpx install claude` (`type: "stdio"`, `command: "mcpx"`,
`args: ["serve", "--transport", "stdio"]`). A customized entry is refused
without editing the file; an absent entry — or an absent `.mcp.json` — is a
no-op and creates nothing. Other servers, other top-level keys, the emptied
`mcpServers` object and the file itself are preserved; a changed file is
rewritten in the same canonical form install uses. This does not delete the
binary, plugins, sessions, instructions or services, or stop a running
process.
