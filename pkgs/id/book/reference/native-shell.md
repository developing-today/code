# id-native-shell

Source: https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-native-shell/src/main.rs

`id-native-shell` is the second binary in `pkgs/id`: a Bevy desktop shell that opens a host's world directory or connects directly to one named world on a node and renders it in a window. It is a workspace member of `pkgs/id` but **not** a default member, so a normal `id` build never builds it. Unlike the `id` binary, which is parsed by clap, this binary has a hand-rolled argument parser with no clap dependency. The parser's behaviour — including what it refuses — is the whole command-line surface.

For the terminal equivalent of the same connection, see [World commands: joining and playing](cli-worlds.md); for the browser equivalent, see [The web UI: pages and HTTP API](web-ui.md).

## Usage

The usage string, verbatim:

```text
usage: id-native-shell [--node <node-id> --capability <cap>] [--world <name>] [--addr <ip:port>]... [--no-relay] or: id-native-shell --suggest-tags <one-file>
```

## Local tag suggestions

Tag suggestions are disabled by default. To explicitly select one file for a
local Ollama request, run `id-native-shell --suggest-tags <file>` in an
interactive terminal. This is a separate mode and cannot be combined with the
world-session flags.

The shell starts an ID-managed Ollama process bound to loopback with
`OLLAMA_NO_CLOUD=1`, then lists the models already installed on the device. It
never downloads a model or falls back to a remote provider. Before reading the
file, it shows the selected model, file basename, exact UTF-8 byte count, local
recipient, and the fact that current ID tags and file text will be sent. Only a
fresh `y` consent proceeds. The file must be valid UTF-8 and no larger than 32
KiB; the shell refuses invalid or changed files rather than truncating them.

Returned suggestions stay in memory until the user accepts each one
individually. An accepted tag is added with `TagStore::set_if_absent`, so an
existing key is never overwritten. Declining a suggestion or the initial
consent makes no suggestion-driven tag write. File contents and prompts are
not written to shell logs, the world capability system, or the world journal.

The mode uses the local ID tag store under the current working directory. If
`id serve` currently owns that store, close it before invoking this mode. If
Ollama is absent, has no installed model, cannot bind a loopback port, or
returns a refusal, timeout, transport error, or invalid response, the shell
fails closed and makes no suggestion-driven tag write. Rollback is to remove
the accepted tags with the existing `id tag del <file> <key>` command and stop
using `--suggest-tags`; normal shell startup remains inference-free.

## Arguments

| Argument                | Value             | Rule                                                                                                                                        |
| ----------------------- | ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `--node <node-id>`      | 64-hex node ID    | Must be given together with `--capability`.                                                                                                 |
| `--capability <cap>`    | Capability string | Must be given together with `--node`.                                                                                                       |
| `--world <name>`        | World name        | Selects one named world on the node for direct join. Omit it (with `--node` and `--capability`) to open the host's world directory instead. |
| `--addr <ip:port>`      | Socket address    | Repeatable. Each occurrence adds a direct address and skips discovery for it.                                                               |
| `--no-relay`            | Flag, no value    | Direct connections only; relay use is disabled.                                                                                             |
| `--suggest-tags <file>` | One selected file | Starts the separate local-only suggestion flow; requires an interactive terminal and fresh consent.                                         |

### The pairing rule

`--node` and `--capability` must be given together. Either one alone is an argument error: the usage text is printed to stderr and the process exits with status `2`.

There is no way to connect with a node ID and no capability, and no way to supply a capability without naming its node, from this command line.

### Environment

One environment variable is read by this binary:

| Name                      | Effect                                                                                                                                                                                                                                                                                                            |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ID_SHELL_FILE_READ_ROOT` | Local opt-in grant for `client.file.read` on the session's world under `LocalBounds::DESIGN_DEFAULT`, simultaneously acknowledging that returned bytes become journaled world data visible to the host/operator and anyone with journal access. Unset (the default): nothing is registered, offered, or executed. |

## There is no `--help` and no `--version`

The parser recognises exactly the arguments above. `--help` is not one of them, and neither is `--version`.

- `id-native-shell --help` is an error: usage text on stderr, exit status `2`.
- `id-native-shell --version` is an error the same way.
- Any unknown flag is an error the same way.

This is deliberate parser behaviour, not a missing feature flag: the hand-rolled parser has no help or version branch at all.

## Exit behaviour

| Outcome                                                                                                                     | Exit status                         |
| --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| Argument error (unknown flag, `--help`, `--version`, unpaired `--node`/`--capability`, `--suggest-tags` with session flags) | `2`, error and usage text on stderr |
| Tag-suggestions refusal (`id-native-shell: tag suggestions refused: ...`)                                                   | `2`, error on stderr                |
| Session-start failure (`id-native-shell: cannot start session: ...`)                                                        | `2`, error on stderr                |
| Directory-start failure (`id-native-shell: cannot start directory: ...`)                                                    | `2`, error on stderr                |
| Clean window close (or completed `--suggest-tags` run)                                                                      | `0`                                 |

`id-native-shell` explicitly returns `2` on argument errors and session-start failures. The [terminal shell](../../crates/id-tui-shell/src/main.rs) also returns `2` on argument errors. The main `id` command returns `1` on handler errors and `2` on clap parse errors.

## Starting unconnected

With no target — no `--node`/`--capability` pair — the window still opens. It opens on an empty view and announces that it is not connected. Nothing is rendered from any world until a connected invocation supplies a node and a capability.

## Worked example

Toy data: a node whose ID is written here as `NODE_ID`, a guest capability written as `CAP`, and a world named `lobby`.

Connected, direct address, no relay:

```text
$ id-native-shell --node NODE_ID --capability CAP --world lobby --addr 192.0.2.10:11204 --no-relay
```

Directory mode (no `--world`; opens the host's world directory and lets each entered world keep its own session bridge):

```text
$ id-native-shell --node NODE_ID --capability CAP
```

Unconnected (empty view):

```text
$ id-native-shell
```

Failures:

```text
$ id-native-shell --node NODE_ID
--node and --capability must be given together
usage: id-native-shell [--node <node-id> --capability <cap>] [--world <name>] [--addr <ip:port>]... [--no-relay] or: id-native-shell --suggest-tags <one-file>
$ echo $?
2

$ id-native-shell --help
unknown argument `--help`
usage: id-native-shell [--node <node-id> --capability <cap>] [--world <name>] [--addr <ip:port>]... [--no-relay] or: id-native-shell --suggest-tags <one-file>
$ echo $?
2
```

The first failure is the pairing rule: `--capability` is missing. The second is the absence of a help flag: `--help` is an unknown flag to this parser.

## `id-tui-shell`

`id-tui-shell` (`crates/id-tui-shell/src/main.rs`, #12818) is the terminal shell for an `id` world session. Unlike `id-native-shell`, it accepts `-h` / `--help` and supports ticket-based joins and explicit module pinning (#19253):

```text
id-tui-shell (--ticket <uri> | --ticket-file <path>) [--addr <ip:port>]... [--no-relay]
id-tui-shell --node <node-id> --capability <cap> [--world <name>]
             [--module-hash <hash> [--release-identity <id>]]
             [--addr <ip:port>]... [--no-relay]
```

| Flag                 | Argument      | Meaning                                                                                                                                                                                         |
| -------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--ticket`           | `<uri>`       | Join using a ticket URI. Cannot be combined with `--node`, `--capability`, `--world`, `--module-hash`, or `--release-identity` (only `--addr` and `--no-relay` are allowed alongside a ticket). |
| `--ticket-file`      | `<path>`      | Read the ticket URI from a file (same mutual-exclusion rule as `--ticket`).                                                                                                                     |
| `--node`             | `<node-id>`   | Target world host node ID (required with `--capability` when not using a ticket).                                                                                                               |
| `--capability`       | `<cap>`       | Guest capability token (required with `--node` when not using a ticket).                                                                                                                        |
| `--world`            | `<name>`      | World name on the host.                                                                                                                                                                         |
| `--module-hash`      | `<hash>`      | Explicitly pin the expected active module hash when the world's active module is not a trusted signed release.                                                                                  |
| `--release-identity` | `<id>`        | Expected publisher identity for a signed release bundle; requires `--module-hash`.                                                                                                              |
| `--addr`             | `<ip:port>`   | Direct socket address hint for the peer; repeatable.                                                                                                                                            |
| `--no-relay`         | none (switch) | Disable relay servers and dial direct addresses only.                                                                                                                                           |
| `-h`, `--help`       | none (switch) | Print usage text and exit `0`.                                                                                                                                                                  |

Argument-parsing errors print the error and usage line to stderr and exit `2`; session errors exit `1`.

## Canonical living specifications and CI

- Native and terminal shell entrypoints: [`id-native-shell/src/main.rs`](../../crates/id-native-shell/src/main.rs) and [`id-tui-shell/src/main.rs`](../../crates/id-tui-shell/src/main.rs)
- Capability negotiation and wants protocol: [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
- Plaza Host ABI v1 contract (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)): [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
- Web Wasm ABI v1 (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) and native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`): [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
- Scheduled workflow registry and CI gates: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md), [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`-`60` minute per-job timeouts), and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`)
- Patch-series exchange: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
