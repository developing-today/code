# World commands: joining and playing

Source: https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-cli/src/cli/world.rs — provenance only; this chapter is complete without following it.

Every `id world` subcommand is a client. No `world` subcommand hosts a world: hosting is `id serve --world`, covered in [serve and publications](cli-serve.md). The commands in this chapter are the participant and authoring side: minting an invite, installing and compiling a program, reading records, joining and chatting, mirroring and downloading, and the local-only commands that scaffold, fork and inspect world directories on disk. The operator side — changing capabilities and profiles, drift, fixtures, replicas and journal files — is in [World commands: administering and verifying](cli-worlds-admin.md). The runtime model behind these commands is in [Worlds and the Roc guest runtime](../concepts/worlds.md) and [Capabilities, ceilings and providers](../concepts/capabilities.md).

Feature gating keeps the command tree discoverable. The `world` parser remains present in every build; without `world-state`, `id world --help` still prints the tree and invocation reports `this build has no world-state support`, exit `1`. A `world-state`-only build keeps journal and rendering operations. Program execution commands — `dev`, `measure`, `replay`, `verify`, `template-create`, `template-resume` and `program` — plus `id match-audit` remain visible but report the missing `sandbox-exec` capability. The default build enables both `world-state` and `sandbox-exec`; the Cargo feature names `world` and `sandbox` are compatibility aliases.

Exit behaviour, all `world` commands unless a command states otherwise: success exits `0`; a handler error prints `Error: <message>` to stderr and exits `1`; a clap parse error (unknown subcommand or flag, missing required argument, conflicting flags, bad value) prints the error and usage to stderr and exits `2`. There is no per-command exit-code table in the binary.

## Common flags

The flags below repeat in each world command's argument struct; they are not global flags. They are stated once here. Each command's own table lists only the flags specific to that command, plus its credential requirement where that differs.

| Flag            | Argument          | Default              | Meaning                                                                                                                                                                                                                       |
| --------------- | ----------------- | -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required positional  | The host's node ID. With `join --via ssh` it is instead the SSH target (see `join`).                                                                                                                                          |
| `--admin-token` | token             | — (none)             | The host's admin secret, as configured with `serve --world-admin-token`. Environment fallback: `ID_WORLD_ADMIN_TOKEN`. The value is never echoed; clap hides environment values for this flag.                                |
| `--capability`  | capability string | — (none)             | A guest capability minted by `world invite`. Environment fallback: `ID_WORLD_CAPABILITY`. The value is never echoed; clap hides environment values for this flag.                                                             |
| `--world`       | name              | host's default world | Which world on the host to use. Environment fallback: `ID_WORLD`. One command overrides this default: `world replica` defaults `--world` to `lobby` (see [World commands: administering and verifying](cli-worlds-admin.md)). |
| `--addr`        | `IP:PORT`         | — (none)             | Direct socket address of the host; repeatable. Giving one skips discovery.                                                                                                                                                    |
| `--no-relay`    | switch            | off                  | Disable relay servers; direct connections only.                                                                                                                                                                               |

A command needs the admin token, a capability, both, or neither, as its own section states. Token and capability values are secrets: this chapter names them and never prints a value. In the examples, `toy-cap-0001` and similar strings are invented toy credentials.

The toy host used throughout this chapter and [World commands: administering and verifying](cli-worlds-admin.md) is the invented node ID `0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef`.

## `invite`

Mints a guest capability on a world host. This is the only way a participant credential comes into existence, and it needs the host's admin token.

```
id world invite <NODE> --name <NAME> [--admin-token <TOKEN>] [OPTIONS]
```

| Flag            | Argument                                                            | Default                        | Meaning                                                                                                                                                                                                                                                                                          |
| --------------- | ------------------------------------------------------------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `<NODE>`        | 64 hex characters                                                   | required                       | The host's node ID.                                                                                                                                                                                                                                                                              |
| `--name`        | string                                                              | required                       | Display name for the new participant. There is no default; omitting it is a clap error, exit `2`.                                                                                                                                                                                                |
| `--admin-token` | token                                                               | — (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret. Required in effect: the host refuses the mint without it.                                                                                                                                                                                                               |
| `--role`        | `spectator\|observer\|player\|guest\|delegator\|builder\|moderator` | `guest`                        | Role preset. `spectator` sees the world but not the chat; `observer` also reads chat; `player` also inputs; `guest` also chats; `delegator` may also mint narrower capabilities. `builder` and `moderator` complete the set of seven accepted values. Any other value is a clap error, exit `2`. |
| `--expires-in`  | duration, e.g. `12h`, `3d`                                          | `7 days`                       | How long the invite works. The maximum is `30 days`.                                                                                                                                                                                                                                             |
| `--uses`        | integer                                                             | unlimited                      | How many committed actions the invite may take. Must be at least `1` when given.                                                                                                                                                                                                                 |
| `--world`       | world name                                                          | host default                   | Select the exact named world; required with `--share`.                                                                                                                                                                                                                                           |
| `--addr`        | `IP:PORT`                                                           | —                              | Direct host address; repeatable. With `--share`, at most 16 are embedded as the ticket's default dial hints.                                                                                                                                                                                     |
| `--share`       | switch                                                              | off                            | Print a complete `id://ticket/<base32>` invitation instead of the raw capability; requires `--world` and a verifiable signed release, and defaults to one use.                                                                                                                                   |
| `--qr-svg`      | file path                                                           | —                              | Write the same invitation payload to a private, create-only SVG file; requires `--share`.                                                                                                                                                                                                        |

Behaviour: without `--share`, only the capability goes to stdout, so it can be captured into a variable or a file. Give that string to the participant; it is the `--capability` value (or the `ID_WORLD_CAPABILITY` environment value) for `records`, `mirror`, `download` and `join`. With `--share`, the printed ticket carries any supplied direct address hints; the joiner uses them by default and can override them with `id join --addr`. More than 16 hints fails locally before the host is contacted. Losing the invite is losing the capability: re-invite rather than trying to recover it. The `--expires-in` and `--uses` bounds are checked locally, before the host is contacted.

Example — invite a toy participant named `toy-guest` as a player for 12 hours:

```
$ id world invite 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --name toy-guest --role player --expires-in 12h --uses 100
```

Failures: a missing `--name` or an unknown `--role` value is a clap error, exit `2`. A wrong or missing admin token is refused by the host, exit `1`. An `--expires-in` value past the 30-day maximum, or a `--uses` of `0`, fails the local bounds check, exit `1`, before any connection is made.

## `install`

Uploads a compiled Wasm module built for the `id` Roc world ABI and activates it on the host.

```
id world install <NODE> <MODULE> [--admin-token <TOKEN>] [OPTIONS]
```

| Flag            | Argument          | Default                        | Meaning                                                                                                                                                                                               |
| --------------- | ----------------- | ------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                       | The host's node ID.                                                                                                                                                                                   |
| `<MODULE>`      | file path         | required                       | The `.wasm` module to upload and activate.                                                                                                                                                            |
| `--admin-token` | token             | — (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                                                                                                                                                                              |
| `--seed`        | integer           | `1`                            | Deterministic seed supplied to the guest initializer. Record it: `world replay` and `world verify` need the same seed later (see [World commands: administering and verifying](cli-worlds-admin.md)). |

Example — install a toy module with the default seed:

```
$ id world install 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    ./toy-world.wasm
```

Failures: a missing module file fails before any upload, exit `1`; the file is read and size-checked locally first, and a module over the world module size limit fails with `module exceeds <N> bytes`, exit `1`. A wrong admin token is refused by the host, exit `1`. A module not built for the Roc world ABI is refused by the host, exit `1`.

## `records`

Prints the world's structured records as one JSON object.

```
id world records <NODE> --capability <CAP> [OPTIONS]
```

| Flag           | Argument          | Default                              | Meaning                              |
| -------------- | ----------------- | ------------------------------------ | ------------------------------------ |
| `<NODE>`       | 64 hex characters | required                             | The host's node ID.                  |
| `--capability` | capability string | required (env `ID_WORLD_CAPABILITY`) | A guest capability for the world.    |
| `--prefix`     | string            | — (none)                             | Only keys starting with this prefix. |

Example — read the records under a toy key prefix:

```
$ id world records 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --capability toy-cap-0001 --prefix toy/
```

Failures: an expired, exhausted or unknown capability is refused by the host, exit `1`. Output on success is the JSON object on stdout; there is no text form.

## `mirror`

Replicates the world's records over iroh with an iroh-docs replica. It runs a local replica endpoint that accepts sync connections. It is not a world host: it serves the replica, not the world program.

```
id world mirror <NODE> --capability <CAP> [OPTIONS]
```

| Flag             | Argument             | Default                              | Meaning                                                                                                       |
| ---------------- | -------------------- | ------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| `<NODE>`         | 64 hex characters    | required                             | The host's node ID.                                                                                           |
| `--capability`   | capability string    | required (env `ID_WORLD_CAPABILITY`) | A guest capability for the world.                                                                             |
| `-f, --follow`   | switch               | off                                  | Keep printing whenever the records change, instead of syncing once and printing the current records.          |
| `--dir`          | path                 | — (none)                             | Store the replica on disk so it survives between runs. Without it the replica is in memory for this run only. |
| `--timeout-secs` | integer, `0..=86400` | `30`                                 | Give up after this many seconds without a completed sync. A value above `86400` is a clap error, exit `2`.    |

Example — keep a persistent toy replica in `./toy-replica` and follow changes:

```
$ id world mirror 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --capability toy-cap-0001 --dir ./toy-replica --follow
```

Failures: no completed sync inside `--timeout-secs` ends the command with an error, exit `1`. An invalid capability is refused by the host, exit `1`.

## `download`

Downloads the module backing the world's current state, verified by hash.

```
id world download <NODE> --capability <CAP> --output <FILE>
```

| Flag           | Argument          | Default                              | Meaning                                                                          |
| -------------- | ----------------- | ------------------------------------ | -------------------------------------------------------------------------------- |
| `<NODE>`       | 64 hex characters | required                             | The host's node ID.                                                              |
| `--capability` | capability string | required (env `ID_WORLD_CAPABILITY`) | A guest capability for the world.                                                |
| `--output`     | file path         | required                             | Where to write the verified module bytes. Omitting it is a clap error, exit `2`. |

Behaviour: the command asks the host for the world's active module hash, downloads the module by that hash (verified by hash), writes the bytes to `--output`, and prints the module hash.

Example:

```
$ id world download 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --capability toy-cap-0001 --output ./toy-downloaded.wasm
```

Failures: a world with no installed module fails with `world has no installed module to download`, exit `1`. A hash mismatch fails the command, exit `1`. An invalid capability is refused by the host, exit `1`.

## `preflight` (offline preview)

Use a saved JSON preflight manifest to see the parity card for the CLI
terminal without connecting to a world:

```sh
id world preflight --manifest ./preflight.json
```

Use the manifest object itself, not the surrounding `preflight_manifest`
session frame. For an authorized HTTP surface that publishes the manifest,
the body of `/.well-known/id/world/{world_id}/preflight` is already in that
form. Save it first; the preview command accepts a local file, not a URL.

This command needs a build with `world-state`, which the default CLI
includes. A minimal build without it prints `this build has no world-state
support` and produces no report. Use a world-enabled binary before
changing the fixture; that message is about the binary, not the manifest.
[Both build profiles were checked through Fleet](https://github.com/developing-today/fleet/actions/runs/50370461020).

The command verifies the manifest's structure and digest, then prints the
offline card. A malformed, altered, or oversized file fails without printing a
card. The preview does not check a live host or release trust, grant consent,
or admit a player. Use the normal [join](#join) for those live checks. No
capability or admin token is required for the local preview.

Add `--json` to receive one versioned report with the world ID, manifest
digest, CLI surface and the same card text. A report says
`verification: "local_manifest_integrity"` and
`live_checks_performed: false`; it is not a join receipt or a trust decision.
Invalid manifests produce no JSON on stdout.

To compare the file with a digest obtained separately, add
`--expect-manifest-digest HEX` (64 lowercase hex characters). A mismatch
produces no report in either mode, even for an internally valid file.
Matching this pin does not check who supplied the digest or authorize a join.

### Inspect an asset cutoff offline

The repository's `asset_budget_probe` example previews a declared asset slot using measurements you supply. It is not an `id world` subcommand, does not load assets, and does not change or prove the behavior of a deployed shell. Run the example binary from a Fleet build for the revision that owns the manifest:

```sh
"$PROBE" app.toml example-world main costs.json shell-cutoff.json
```

The arguments are manifest path, app ID, requested slot ID, costs file, then an optional shell cutoff file. Each input must be a regular file of at most 256 KiB. In this illustrative observation file, `main` and `lite` must correspond to declared slots, and `lite` must be the manifest's fallback for `main`:

```json
{ "main": { "blob_bytes": 120 }, "lite": { "blob_bytes": 40 } }
```

With a shell cutoff file containing `{"max_blob_bytes":90}` and no other active cutoffs, the nested `choice.choice` is `fallback` and `primary_shortfalls` records the primary excess. The report says `observations: caller_supplied` and `assets_loaded: false`. App and shell limits apply to both candidates, each with its own slot limit. An omitted observation field is unknown, not zero. If an active limit cannot be assessed for the primary and no definite excess is known, the result is `no_qualified_asset`; the fallback is not used to guess past missing primary evidence. A missing primary observation object or an unknown requested slot is an input error, not a selection result.

## `join`

Joins a world and chats. Stdin lines are chat; `/input <hex>` sends opaque input. Server frames print as JSON lines on stdout.

A host with an active module admits only joins that name it. Over iroh the command first asks the host which module the world runs and checks that module's signed release: the publisher must be on the host's trust list, the bundle and release proof signatures must verify, and the manifest must name the module the host runs. The join then names the module hash and the release identity, and the host rechecks both. Over SSH the gateway binds the join to its active module itself.

```
id world join <NODE> --capability <CAP> [OPTIONS]
id world join --invitation <TEXT> [--receipt <PATH>] [OPTIONS]
```

| Flag                 | Argument                                             | Default                                                             | Meaning                                                                                                                                                                 |
| -------------------- | ---------------------------------------------------- | ------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<NODE>`             | 64 hex characters, or an SSH target with `--via ssh` | required unless `--invitation` is given                             | With `iroh`, the host's node ID. With `ssh`, `[user@]host[:port]` of the host's world SSH server.                                                                       |
| `--capability`       | capability string                                    | required unless `--invitation` is given (env `ID_WORLD_CAPABILITY`) | A guest capability for the world. With `--via ssh` it is presented over the SSH channel.                                                                                |
| `--invitation`       | invitation text                                      | — (none)                                                            | One complete text invitation from `id world invite --share`; supplies target and capability without `<NODE>` / `--capability`.                                          |
| `--receipt`          | file path                                            | — (none)                                                            | Write a private, create-only JSON receipt after the invitation joins and receives the world's first snapshot. Requires `--invitation`; conflicts with `--after`.        |
| `--after`            | integer (sequence)                                   | — (none)                                                            | Replay events after this sequence instead of receiving a full snapshot.                                                                                                 |
| `--command-mode`     | switch                                               | off                                                                 | Parse stdin lines as commands (`/chat`, `/records`, `/stats`, `/caps`, `/quit`, and the rest of the in-session command set) instead of sending every line as chat.      |
| `--json`             | switch                                               | off                                                                 | Emit local command responses as JSONL records on stdout. Requires `--command-mode`; giving it alone is a clap error, exit `2`.                                          |
| `--via`              | `iroh\|ssh`                                          | `iroh`                                                              | How to reach the host: an iroh QUIC stream to the node ID, or an exec channel on the host's world SSH server, for networks and jump hosts that only pass SSH.           |
| `--ssh-host-key`     | fingerprint, `SHA256:...`                            | — (none)                                                            | With `--via ssh`: the host key fingerprint `id serve` prints. Without it, the key must be in `~/.ssh/known_hosts`.                                                      |
| `--module-hash`      | module hash                                          | — (none)                                                            | Bind the join to this module instead of verifying the world's signed release first. For a module you trust some other way, such as a raw module you installed yourself. |
| `--release-identity` | SHA-256 of the signed manifest, hex                  | — (none)                                                            | With `--module-hash`: the release identity to bind the join to as well.                                                                                                 |

Example — join in command mode with JSONL responses, over SSH:

```
$ id world join toyuser@toyhost.example:2222 --capability toy-cap-0001 \
    --via ssh --command-mode --json
```

Example — a plain chat join over iroh, resuming after sequence 40:

```
$ id world join 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --capability toy-cap-0001 --after 40
```

Failures: `--json` without `--command-mode` is a clap error, exit `2`. An unknown `--via` value is a clap error, exit `2`. An invalid capability is refused by the host, exit `1`. With `--via ssh`, a host key that matches neither `--ssh-host-key` nor `~/.ssh/known_hosts` fails the connection, exit `1`. Over iroh, a world whose module has no verifiable signed release fails before the join, exit `1`; pass `--module-hash` to join a module you trust. `--release-identity` without `--module-hash`, `--receipt` without `--invitation`, or `--receipt` together with `--after` is a clap error, exit `2`.

## `id share`

Mint a complete `id://ticket/<base32>` invitation through the same signed-release path as `id world invite --share`. This command is a client of an already-running host, not a hosting command. It never falls back to printing a raw capability.

```sh
id share <NODE> --name <NAME> --world <WORLD> [--admin-token <TOKEN>] [OPTIONS]
```

| Argument/flag   | Default                | Meaning                                                                                                                                    |
| --------------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `<NODE>`        | required               | Host node ID (64 hex characters).                                                                                                          |
| `--name`        | required               | Participant display name.                                                                                                                  |
| `--world`       | required               | Exact named world; no host-default or `ID_WORLD` fallback.                                                                                 |
| `--admin-token` | `ID_WORLD_ADMIN_TOKEN` | Host admin secret; required from the flag or environment.                                                                                  |
| `--role`        | guest                  | `spectator`, `observer`, `player`, `guest`, `delegator`, `builder` or `moderator`.                                                         |
| `--expires-in`  | 7 days                 | Duration such as `12h`; maximum 30 days.                                                                                                   |
| `--uses`        | 1                      | Maximum committed actions; at least 1.                                                                                                     |
| `--addr`        | none                   | Repeatable direct `IP:PORT` address hints (maximum 16). When sharing, these are embedded in the ticket as the joiner's default dial hints. |
| `--no-relay`    | false                  | Direct-only connection.                                                                                                                    |
| `--qr-svg`      | none                   | Write the identical ticket payload as a private, create-only SVG QR file.                                                                  |

```sh
id share "$NODE" --name Friend --world garden --expires-in 12h --qr-svg invite.svg
# Send the printed id://ticket/... invitation to the friend, who runs:
id join 'id://ticket/XYZ...'
```

The host must have an active release signed by a trusted publisher. Bounds and named-world validation run before connecting; authorization and signed-release verification use the existing invite handler. A missing/unverifiable signed release fails instead of emitting a raw capability. The QR file is never overwritten. No extra `--share` flag is needed or accepted. Unknown identity/release overrides, extra positional nodes and alternate transport flags fail in the parser. `world invite` keeps its raw-capability default and explicit `--share` mode.

## `id join`

A one-argument shorthand for a complete `id://ticket/<base32>` invitation. It accepts no node or capability arguments: the ticket carries both, plus the exact world, signed-release identity, and any direct address hints supplied when it was minted. The command verifies it with the same path as `world join --invitation`.

```
id join <TICKET> [--addr IP:PORT] [--no-relay] [--after N] [--receipt PATH] [--command-mode [--json]]
```

| Flag             | Argument  | Default  | Meaning                                                                                                       |
| ---------------- | --------- | -------- | ------------------------------------------------------------------------------------------------------------- |
| `<TICKET>`       | string    | required | The complete invitation from `id share` or `id world invite --share`.                                         |
| `--addr`         | `IP:PORT` | —        | Direct host address; repeatable, skips discovery. These explicit values override address hints in the ticket. |
| `--no-relay`     | switch    | off      | Direct connections only.                                                                                      |
| `--after`        | integer   | —        | Replay events after this sequence instead of receiving a snapshot.                                            |
| `--receipt`      | path      | —        | Write a private JSON receipt after the first snapshot.                                                        |
| `--command-mode` | switch    | off      | Parse stdin as commands rather than sending every line as chat.                                               |
| `--json`         | switch    | off      | JSONL local responses; requires `--command-mode`.                                                             |

With no `--addr`, `id join` tries the ticket's direct address hints before Iroh discovery. Older tickets without hints continue to use discovery. Use `--addr` to choose a different route explicitly.

Examples:

```
id join 'id://ticket/XYZ...'
id join 'id://ticket/XYZ...' --addr 127.0.0.1:17001 --no-relay --command-mode --json
```

Failures: a non-ticket positional is decoded and refused as an invalid invitation, exit `1`. `--json` without `--command-mode` is a clap error, exit `2`. Explicit `NODE`, `--capability`, `--module-hash`, `--release-identity`, `--via`, `--ssh-host-key` and `--world` are unknown arguments at this surface, so the parser rejects them rather than letting them override the ticket. `id world join` keeps its full existing interface.

### If the host cannot be reached

A connection failure does not establish that the host is asleep. Confirm
with the host operator that the named world is running and reachable. If a
ticket's embedded address is stale, retry with the host's current `--addr`;
an explicit address changes where the client dials, not the world or signed
release the ticket requires. Do not add `--no-relay` unless a direct route
works or relay use is intentionally disabled.

If the ticket itself has expired or the release cannot be verified, a
different address does not fix it. Ask the host to confirm the release and
issue a fresh invitation if needed. Share the ticket only with its intended
recipient; redact it and any receipt from logs or screenshots. This terminal
flow needs a reachable host to join. It does not queue turns for offline
delivery or start a substitute host.

## `ssh-tunnel`

Reaches a host's world SSH server through iroh, so an ordinary `ssh` client can reach a world behind NAT. This command takes no capability and no admin token: the capability is the SSH password the `ssh` client presents.

```
id world ssh-tunnel <NODE> [--listen <ADDR> | --stdio] [OPTIONS]
```

| Flag       | Argument          | Default  | Meaning                                                                                    |
| ---------- | ----------------- | -------- | ------------------------------------------------------------------------------------------ |
| `<NODE>`   | 64 hex characters | required | The host's node ID.                                                                        |
| `--listen` | address           | — (none) | Local address to listen on. Loopback only is recommended. Conflicts with `--stdio`.        |
| `--stdio`  | switch            | off      | Speak SSH on stdin/stdout, for use as an `ssh -o ProxyCommand`. Conflicts with `--listen`. |

Example — listen locally, then connect with a normal `ssh` client (the password is the guest capability):

```
$ id world ssh-tunnel 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --listen 127.0.0.1:2222
$ ssh -p 2222 toy-world@127.0.0.1
```

Failures: `--listen` together with `--stdio` is a clap error, exit `2`. An unreachable host fails the tunnel, exit `1`.

### Display modes over SSH

A raw shell session paints its frames one of four ways, chosen per session with the `ID_DISPLAY` environment request (`ssh -o SetEnv=ID_DISPLAY=<mode>`, or `SendEnv` in `~/.ssh/config`). The tunnel passes the request through untouched. The mode changes only the painting — the world program sends the same frames either way — with one exception: `text` also makes the session's input line oriented.

| Mode        | Painting                                                                                                                                                                                                                                                                                                                  |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `auto`      | The default when `ID_DISPLAY` is not sent: the alternate screen, with the presentation tier the terminal probe selects. Nothing changes for anyone who does not ask.                                                                                                                                                      |
| `alternate` | The alternate screen, painted with cursor addressing at Tier 2 or better. Choosing it states the terminal has cursor addressing; Tier 1 extras (synchronized output, graphics) still require the probe's positive evidence. The cursor is hidden for the session and shown again on exit.                                 |
| `primary`   | No alternate screen: the session homes and erases in the primary buffer, then paints each frame transition with cursor addressing. On exit the cursor is shown and moved below the final frame, which stays on show in scrollback.                                                                                        |
| `text`      | The low-write mode: no escape sequences are ever written. After the first view, only changed lines are sent; a resize sends the full frame again. Input is line oriented, parsed exactly like command mode's lines, so commands and moves are typed as lines. Suits dumb terminals, slow links, logs, and screen readers. |

Failures: an `ID_DISPLAY` value outside the four names refuses the join with a one-line message naming the four values; the value sent is not echoed. Command mode (`cmd:`) is line oriented and ignores `ID_DISPLAY`.

## `compile`

Compiles Roc sources on the host and installs the result. The host rewrites the app's `pf: platform "..."` path to its staged copy of the world platform, so any relative platform path in the source works.

```
id world compile <NODE> <MAIN_FILE> [--admin-token <TOKEN>] [OPTIONS]
```

| Flag            | Argument          | Default                        | Meaning                                                                                                                                           |
| --------------- | ----------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                       | The host's node ID.                                                                                                                               |
| `<MAIN_FILE>`   | file path         | required                       | The app's `main.roc`.                                                                                                                             |
| `-f, --file`    | file path         | — (none)                       | Additional source files; repeatable. Paths become file names on the host.                                                                         |
| `--seed`        | integer           | random                         | Seed for the compiled program's initializer. Omitted means a random seed is chosen; contrast `install` and `dev`, where the seed defaults to `1`. |
| `--admin-token` | token             | — (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                                                                                                                          |
| `--native`      | switch            | off                            | Build a native worker (x64musl) instead of Wasm. The host must run with `--world-native` and a platform with native targets.                      |

Example — compile a toy app from its main file plus one extra source:

```
$ id world compile 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    ./toy-app/main.roc --file ./toy-app/helpers.roc --seed 7
```

Failures: a Roc compile error on the host fails the command, exit `1`. `--native` against a host that does not run with `--world-native` is refused, exit `1`. A wrong admin token is refused, exit `1`.

## `dev`

The offline authoring loop. It compiles a Roc world app locally and launches it in a disposable in-memory scratch world. It is fully offline: no host is contacted, nothing is installed into a named world, and the scratch world is discarded when the session ends. It prints one JSON report: the compiled module's provenance, the initial view, and the view after each `--input`.

This command requires `sandbox-exec`; a state-only build keeps it in help and reports execution unavailable when invoked.

```
id world dev <DIR> [OPTIONS]
```

| Flag                  | Argument               | Default                                                                   | Meaning                                                                                                                                                                                                                                                                                                                                                |
| --------------------- | ---------------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `<DIR>`               | directory path         | required                                                                  | App directory holding the app's `main.roc` and its sibling `.roc` sources.                                                                                                                                                                                                                                                                             |
| `--platform`          | directory              | the platform path `main.roc` declares, resolved against the app directory | World platform directory (or its `platform.roc` file).                                                                                                                                                                                                                                                                                                 |
| `--roc`               | binary                 | `ID_ROC_BIN`, then the bundled toolchain lookup the host compiler uses    | Roc compiler binary. This flag has no clap environment fallback of its own; the default resolution consults `ID_ROC_BIN`.                                                                                                                                                                                                                              |
| `--seed`              | integer                | `1`                                                                       | Deterministic seed for the scratch world's guest initializer.                                                                                                                                                                                                                                                                                          |
| `--input`             | text                   | — (none)                                                                  | Input to send to the scratch world after launch, as the dev guest; repeatable, in order. The view is reported after each input.                                                                                                                                                                                                                        |
| `--fixture`           | file path              | — (none)                                                                  | Fixture to replay against the compiled candidate before launch; repeatable, in order. A fixture whose replayed records mismatch its recorded expectation blocks promotion: the candidate is not launched and the command fails. Fixtures recorded under an earlier module hash still replay (the cross-module regression mode) and the report says so. |
| `--fuzz`              | file path              | — (none)                                                                  | Deterministic fuzz declaration file: a bounded, versioned JSON file naming a generated input alphabet and the invariants the compiled candidate must hold. Given, the command compiles the candidate and runs a fuzz campaign instead of launching a session.                                                                                          |
| `--fuzz-seed`         | integer                | `42`                                                                      | Seed for the fuzz campaign's input generator. The same declaration, seed and case budget reproduce the same input sequences and the same first failure.                                                                                                                                                                                                |
| `--fuzz-cases`        | integer                | `32`                                                                      | Bounded fuzz case budget. Cases are generated input sequences, each applied to a fresh scratch world.                                                                                                                                                                                                                                                  |
| `--watch`             | switch                 | off                                                                       | Watch the app's declared sources and hot-swap each debounced change into the scratch world. A failed or stale candidate leaves the last-good program running.                                                                                                                                                                                          |
| `--watch-max-cycles`  | integer                | `1000`                                                                    | Bounded watch poll budget; the session ends on its own after this many polls.                                                                                                                                                                                                                                                                          |
| `--watch-debounce-ms` | integer (milliseconds) | `150`                                                                     | Debounce window for watch polls; change events inside the window coalesce into one candidate.                                                                                                                                                                                                                                                          |

Example — compile a toy app, launch it, and send two inputs:

```
$ id world dev ./toy-app --input "toy move one" --input "toy move two"
```

Example — run a toy fuzz campaign instead of a session:

```
$ id world dev ./toy-app --fuzz ./toy-fuzz.json --fuzz-seed 42 --fuzz-cases 32
```

Failures: a compile error fails the command, exit `1`, and no scratch world is launched. A fixture mismatch fails the command, exit `1`, and the candidate is not launched. Without `sandbox-exec`, the subcommand remains visible and returns an execution-unavailable error, exit `1`.

## `caps` (read form)

Shows a world's capabilities. The change form (`--grant`, `--revoke`, `--ceiling`) is in [World commands: administering and verifying](cli-worlds-admin.md).

```
id world caps <NODE> [--capability <CAP>] [--admin-token <TOKEN>]
```

| Flag            | Argument          | Default                        | Meaning                                                      |
| --------------- | ----------------- | ------------------------------ | ------------------------------------------------------------ |
| `<NODE>`        | 64 hex characters | required                       | The host's node ID.                                          |
| `--capability`  | capability string | — (env `ID_WORLD_CAPABILITY`)  | A guest capability. Sufficient on its own for the read form. |
| `--admin-token` | token             | — (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret. Optional for the read form.         |

Behaviour: with no `--grant`, `--revoke` or `--ceiling`, the command prints what the world has granted, what its program wants, and what it has used. It needs only a guest capability.

Example:

```
$ id world caps 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --capability toy-cap-0001
```

Failures: an invalid capability is refused by the host, exit `1`.

## `profile` (read form)

Views a world's requested execution profile bounds. The write form (any limit flag) is in [World commands: administering and verifying](cli-worlds-admin.md).

```
id world profile <NODE> [--capability <CAP>] [--admin-token <TOKEN>]
```

| Flag            | Argument          | Default                        | Meaning                                                                |
| --------------- | ----------------- | ------------------------------ | ---------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                       | The host's node ID.                                                    |
| `--capability`  | capability string | — (env `ID_WORLD_CAPABILITY`)  | A guest capability; sufficient to inspect the profile.                 |
| `--admin-token` | token             | — (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret; the alternative credential for the read form. |

Behaviour: with no limit flag, the command prints the current persisted profile. It requires either `--admin-token` or a guest `--capability`.

Example:

```
$ id world profile 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --capability toy-cap-0001
```

Failures: giving neither credential fails the command, exit `1`. An invalid credential is refused by the host, exit `1`.

## `new`

Scaffolds a new Roc world app directory. Local only; no host is contacted.

```
id world new <DIR> [--name <NAME>]
```

| Flag     | Argument       | Default  | Meaning                                          |
| -------- | -------------- | -------- | ------------------------------------------------ |
| `<DIR>`  | directory path | required | Directory to create. It must be absent or empty. |
| `--name` | string         | `world`  | App name used in the README and the Wasm output. |

Behaviour: writes `main.roc`, `build.sh` and `README.md` into the directory. The platform path in the scaffold points at `../roc-world/platform.roc`, so create the directory next to a checkout of the `examples/roc-world` platform.

Example:

```
$ id world new ./toy-app --name toy-app
```

Failures: a directory that exists and is not empty fails the command, exit `1`, and nothing is written into it by this command.

## `fork`

Forks a durable world on disk into a new world. Local only; no host is contacted.

```
id world fork <SOURCE_DIR> <DIR> [OPTIONS]
```

| Flag           | Argument                        | Default                      | Meaning                                                                                     |
| -------------- | ------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------- |
| `<SOURCE_DIR>` | directory path                  | required                     | Directory of the world to fork (the one holding `journal.jsonl`).                           |
| `<DIR>`        | directory path                  | required                     | Directory to create for the fork. It must be absent or empty.                               |
| `--name`       | string (`a-z`, `0-9`, `-`, `_`) | destination directory's name | The new world's ID. The default is the ID a host serving that directory will open it under. |
| `--template`   | switch                          | off                          | Mark the fork reusable as a template, recorded in its provenance (see `provenance` below).  |
| `--json`       | switch                          | off                          | Print one JSON object instead of text lines.                                                |

Behaviour: copies the source world's journal and modules into the destination directory under a new world ID and records the fork provenance in the new journal. Only the journal and the modules are copied: no seed secret or other source file comes along. On success it prints `forked <DIR>`.

Example:

```
$ id world fork ./toy-world-dir ./toy-world-copy --name toy-world-copy
```

Failures: a destination that exists and is not empty fails the command, exit `1`. A source directory without a `journal.jsonl` fails the command, exit `1`.

## `template-export`

Exports a durable world on disk as a template bundle (#8282). Local only; no host is contacted. This is a different mechanism from `fork --template`, which only marks a fork reusable in its provenance: a template bundle is a file other worlds are created from with `template-create` below.

```
id world template-export <DIR> <OUT> [OPTIONS]
```

| Flag           | Argument       | Default  | Meaning                                                             |
| -------------- | -------------- | -------- | ------------------------------------------------------------------- |
| `<DIR>`        | directory path | required | Directory of the world to export (the one holding `journal.jsonl`). |
| `<OUT>`        | file path      | required | File to write the template to. It must not exist yet.               |
| `--keep-state` | `kv` key       | none     | A `kv` key to carry as template state. Repeatable.                  |
| `--json`       | switch         | off      | Print one JSON object instead of text lines.                        |

Behaviour: writes the template as JSON: the active program as a bundle reference and the `kv` entries named with `--keep-state`. Capabilities, author keys and grants are stripped and only counted.

Example:

```
$ id world template-export ./toy-world-dir ./toy-template.json --keep-state settings
```

Failures: a program that was not installed from a bundle is refused, exit `1`. An `<OUT>` file that already exists fails the command, exit `1`.

## `template-create`

Creates a new durable world on disk from a template (#8282). Local only; no host or network is contacted.

```
id world template-create <TEMPLATE> <DIR> [OPTIONS]
```

| Flag          | Argument                        | Default          | Meaning                                                                                                 |
| ------------- | ------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------- |
| `<TEMPLATE>`  | file path                       | required         | Template file written by `id world template-export`.                                                    |
| `<DIR>`       | directory path                  | required         | Directory to create the world in. It must be absent or empty.                                           |
| `--name`      | string (`a-z`, `0-9`, `-`, `_`) | directory's name | The new world's ID.                                                                                     |
| `--bundle`    | file path                       | none             | A program bundle file the template may name. Repeatable.                                                |
| `--trust-key` | hex (64 characters)             | none             | An author key whose bundles the new world trusts. Repeatable. With none, the world keeps no trust list. |
| `--seed`      | integer                         | `1`              | Deterministic seed supplied to the program's initializer.                                               |
| `--json`      | switch                          | off              | Print one JSON object instead of text lines.                                                            |

Behaviour: the world gets a fresh id and starts with the template's state. Each program the template names installs from a bundle file given with `--bundle`, through the same verification as a sideloaded bundle. A program with no matching bundle is recorded in the world's `template-gaps.json` instead; `template-resume` below fills those gaps later.

Example:

```
$ id world template-create ./toy-template.json ./toy-world-2 --bundle ./toy-program.bundle
```

Failures: a directory that exists and is not empty fails the command, exit `1`.

## `template-resume`

Installs the programs a template-created world is still missing (#8282). Local only; no host or network is contacted.

```
id world template-resume <DIR> [OPTIONS]
```

| Flag          | Argument            | Default  | Meaning                                                                                             |
| ------------- | ------------------- | -------- | --------------------------------------------------------------------------------------------------- |
| `<DIR>`       | directory path      | required | Directory of the template-created world.                                                            |
| `--bundle`    | file path           | none     | A program bundle file that may fill a gap. Repeatable.                                              |
| `--trust-key` | hex (64 characters) | none     | An author key whose bundles the world trusts. Repeatable. With none, the world keeps no trust list. |
| `--seed`      | integer             | `1`      | Deterministic seed supplied to the program's initializer.                                           |
| `--json`      | switch              | off      | Print one JSON object instead of text lines.                                                        |

Behaviour: reads the world's `template-gaps.json` and installs each recorded program whose exact bundle is given with `--bundle`, through the same verification as a sideloaded bundle. Programs still missing stay recorded.

Example:

```
$ id world template-resume ./toy-world-2 --bundle ./toy-program.bundle
```

Failures: none specific to this subcommand beyond the common exit behaviour.

## `provenance`

Prints a durable world's provenance from its journal. Local only; no host is contacted.

```
id world provenance <DIR> [--json]
```

| Flag     | Argument       | Default  | Meaning                                                              |
| -------- | -------------- | -------- | -------------------------------------------------------------------- |
| `<DIR>`  | directory path | required | Directory of the world to inspect (the one holding `journal.jsonl`). |
| `--json` | switch         | off      | Print one JSON object instead of text lines.                         |

Behaviour: prints the world's ID and, for a fork, the world it was forked from, the module hash at the fork point, and whether it was marked a template.

Example:

```
$ id world provenance ./toy-world-copy
```

Failures: a directory without a readable `journal.jsonl` fails the command, exit `1`.

## `owner`

Prints a durable world's owner report: joins, on-disk storage, and which facts are unavailable and why. Local only: it reads the world directory, contacts no host, never wakes a world and writes nothing, so live-only facts (connected members, program runs) are reported unavailable. Only the user who owns the world directory, or root, may read it.

```
id world owner <DIR> [OPTIONS]
```

| Flag      | Argument                   | Default  | Meaning                                                                |
| --------- | -------------------------- | -------- | ---------------------------------------------------------------------- |
| `<DIR>`   | directory path             | required | Directory of the world to report on (the one holding `journal.jsonl`). |
| `--since` | duration, e.g. `12h`, `7d` | `7d`     | The window the report covers, ending now.                              |
| `--json`  | switch                     | off      | Print one JSON object (schema version `1`) instead of text.            |

Example:

```
$ id world owner ./toy-world-dir --since 12h --json
```

Failures: a directory the invoking user does not own (and is not root for) fails the command, exit `1`. A directory without a `journal.jsonl` fails the command, exit `1`.

## `program`

Owner actions on a durable world directory's installed program bundle (`WorldProgramArgs` / `ProgramCommand` in `cli/world.rs`). Requires `sandbox-exec`.

```
id world program updates <DIR> [--bundle <FILE>]... [--json]
id world program update <DIR> --bundle <FILE> [--trust-key <HEX>]... [--seed <N>] [--approve] [--json]
id world program history <DIR> [--json]
id world program policy <DIR> <pinned|tracking> [--json]
```

| Subcommand | Flags and arguments                                                                                           | Behaviour                                                                                                                                                                                               |
| ---------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `updates`  | `<DIR>`, repeatable `--bundle <FILE>`, `--json`                                                               | Lists which given bundle files are later releases on the world's installed program line. Changes nothing.                                                                                               |
| `update`   | `<DIR>`, `--bundle <FILE>`, repeatable `--trust-key <HEX>`, `--seed <N>` (default `1`), `--approve`, `--json` | Updates the installed program to a later release while carrying running state forward. An update outside the envelope (new ABI or wider capabilities) requires `--approve`; without it nothing changes. |
| `history`  | `<DIR>`, `--json`                                                                                             | Lists the world's bundle installs oldest first from `journal.jsonl` (version, journal sequence, policy). Read-only; does not open the world.                                                            |
| `policy`   | `<DIR>`, `<pinned\|tracking>`, `--json`                                                                       | Sets how the world's bundle install follows later versions (`pinned` keeps the exact content hash; `tracking` discovers later versions on the same `(author, name)` line). Journaled across restarts.   |

Example:

```
$ id world program updates ./toy-world-dir --bundle ./release-v2.bundle
$ id world program update ./toy-world-dir --bundle ./release-v2.bundle --approve --json
```

Failures: missing `journal.jsonl`, untrusted or incompatible bundles, or an out-of-envelope update without `--approve` fail the command, exit `1`.

## `list` (public directory form)

Lists the worlds a host serves. The admin form is in [World commands: administering and verifying](cli-worlds-admin.md).

```
id world list <NODE> [--json]
```

| Flag            | Argument          | Default                        | Meaning                                                                        |
| --------------- | ----------------- | ------------------------------ | ------------------------------------------------------------------------------ |
| `<NODE>`        | 64 hex characters | required                       | The host's node ID.                                                            |
| `--admin-token` | token             | — (env `ID_WORLD_ADMIN_TOKEN`) | Optional. Omit it to read the public directory; give it for the admin listing. |
| `--json`        | switch            | off                            | Print one JSON object instead of tab-separated lines.                          |

Behaviour: without `--admin-token` this reads the host's public directory: world names, loaded state and presence counts. It needs no credential.

Example:

```
$ id world list 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

Failures: `--json` without `--command-mode` is a clap error, exit `2`. An unknown `--via` value is a clap error, exit `2`. An invalid capability is refused by the host, exit `1`. With `--via ssh`, a host key that matches neither `--ssh-host-key` nor `~/.ssh/known_hosts` fails the connection, exit `1`. Over iroh, a world whose module has no verifiable signed release fails before the join, exit `1`; pass `--module-hash` to join a module you trust. `--release-identity` without `--module-hash`, `--receipt` without `--invitation`, or `--receipt` combined with `--after` are clap errors, exit `2`.
Failures: an unreachable host fails the command, exit `1`.
Inspects, updates, and configures the update policy of a durable world's installed program bundle (`#8546`). Local only: the world is opened offline for one owner act, and no host or registry is contacted. Requires the `sandbox-exec` (alias `sandbox`) feature.
id world program <ACTION> <DIR> [OPTIONS]
Subcommands (`ProgramCommand` in `crates/id-cli/src/cli/world.rs`):
| Subcommand | Positional / Flags | Default | Meaning |
| --- | --- | --- | --- |
| `updates` | `<DIR>`, `--bundle <FILE>` (repeatable), `--json` | text output | List which of the given bundle files are later releases of the world's installed program line. Changes nothing. |
| `update` | `<DIR>`, `--bundle <FILE>` (required), `--trust-key <HEX>` (repeatable, 64 hex chars), `--seed <U64>`, `--approve`, `--json` | `--seed 1`, no trust list, `--approve` off | Update the world's installed program to a later release from a bundle file while carrying running state forward. An update outside the envelope (new ABI or wider capabilities) applies only with `--approve`; without it, nothing changes. |
| `history` | `<DIR>`, `--json` | text output | List the world's bundle installs, oldest first, as recorded in `journal.jsonl` (version, journal sequence, and policy). Read-only; does not open the world. |
| `policy` | `<DIR>`, `<POLICY>` (`pinned` or `tracking`), `--json` | required `<POLICY>` | Set how the world's bundle install follows later versions (`pinned` keeps the exact content hash; `tracking` discovers later releases on the same `(author, name)` line). Journaled and survives restart. |
Example — check candidate bundles and inspect install history:
$ id world program updates ./toy-world-dir --bundle ./next-release.idbundle --json
$ id world program history ./toy-world-dir --json
Failures: a missing `journal.jsonl`, an untrusted or invalid bundle, or an out-of-envelope update without `--approve` fails the command, exit `1`. An unknown subcommand or policy value is a clap error, exit `2`.
## `lookup`
Fetches a world's signed announcement from pkarr relays by its world ID, verifies the signature, and prints it as JSON (`#10706`). Pairs with `id world announce` (covered in [World commands: administering and verifying](cli-worlds-admin.md)).
id world lookup <WORLD_ID> [--relay <URL>...]
| Flag | Argument | Default | Meaning |
| --- | --- | --- | --- |
| `<WORLD_ID>` | 64 hex characters | required positional | The world ID to look up on pkarr relays. |
| `--relay` | URL | developing-today default relay | A pkarr relay base URL; repeatable. |
$ id world lookup 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
Failures: a malformed world ID, an unreachable relay, a missing announcement, or a failed signature verification exits `1`.
| `<NODE>`             | 64 hex characters, or an SSH target with `--via ssh` | required unless `--invitation`       | With `iroh`, the host's node ID. With `ssh`, `[user@]host[:port]` of the host's world SSH server.                                                                       |
| `--capability`       | capability string                                    | required unless `--invitation` (env `ID_WORLD_CAPABILITY`) | A guest capability for the world. With `--via ssh` it is presented over the SSH channel.                                                                                |
| `--invitation`       | text invitation                                      | — (none)                             | One complete text invitation from `id world invite --share`; makes `<NODE>` and `--capability` optional.                                                                |
| `--receipt`          | file path                                            | — (none)                             | Write a private, create-only JSON receipt after the invitation joins and receives the world's first snapshot. Requires `--invitation` and conflicts with `--after`.     |
