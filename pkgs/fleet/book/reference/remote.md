# fleet remote

`fleet remote` keeps named connections to other fleet instances (design
#10393 D3, slice S2). It is in the full build only; `fleet-serve` and
`fleet-connect` answer with the usual stub (exit 69).

Running any fleet subcommand on remotes (`fleet --on <selector> ...`) is a
later slice (S3). This slice records remotes and holds the dial that slice
uses.

## The record

Each remote is one unit:

- **alias**: a friendly name, unique per fleet, matching
  `[A-Za-z_][A-Za-z0-9_-]*`.
- **endpoint**: `ssh://[user@]host[:port]`, an `http://` or `https://` URL,
  or an iroh node ID or ticket.
- **auth**: the name of the fleet secret route that authenticates the
  connection, never its value. For `ssh://` the route holds the private key.
  The value is resolved when a connection opens and is never written to the
  remotes file, the stats file or a receipt.
- **identity**: the peer's expected identity, an ssh host key
  (`"<keytype> <base64>"`) or an iroh node ID. A mismatch fails closed.
- **promotable**: whether the remote lets a caller promote its own
  connections (design D5, a later slice). Default false.

The remotes file is `remotes.json` beside `fleet.toml`
(`${XDG_CONFIG_HOME:-~/.config}/fleet/`, or the directory of `FLEET_CONFIG`),
written atomically and owner-only (0600). Call counters live in
`remote-stats.json` under the state directory
(`${XDG_STATE_HOME:-~/.local/state}/fleet/`).

## Verbs

```
fleet remote add <alias> <endpoint> [--identity KEY] [--auth ROUTE] [--promotable] [--replace]
fleet remote remove <alias>
fleet remote list [--json]
fleet remote show <alias> [--json]
fleet remote stats [<alias>] [--json]
```

- `add` records a remote. An `ssh://` remote needs `--identity`, because a
  dial never trusts a host key on first use. An existing alias is refused
  unless `--replace` is given. `--auth` must be a valid secret route name.
- `remove` forgets a remote and its stats.
- `list` prints every remote: alias, endpoint, auth route (or `none`),
  whether an identity is pinned, and `promotable` when set.
- `show` prints one remote's record, its endpoint kind and its counters.
- `stats` prints calls, `ok`, `failed` and `unreachable` counts, when the
  peer last answered, and the last latency, for one remote or all.

A usage error exits 2; any other refusal exits 1.

## The dial

Each dial runs remote `fleet` with the caller's argv, once:

- **ssh only for now.** iroh and HTTP endpoints are recorded and dial as
  `unreachable` until pass 2's identity code lands.
- **Pinned identity.** The expected host key goes into a private
  known_hosts file under a fixed `HostKeyAlias`, with
  `StrictHostKeyChecking=yes`, the global known_hosts ignored and
  `BatchMode=yes`. A key that does not match ends the target as
  `unreachable` with `identity mismatch`, after one ssh attempt: no retry and
  no fallback route. A remote with no pinned identity is `unreachable`
  without a dial.
- **Auth per connection.** The auth route resolves through fleet's secret
  chain as the connection opens. A route that does not resolve ends the
  target as `failed`, naming the route, without a dial. The key goes to ssh
  through an owner-only file that is deleted when the dial ends.
- **Context.** The caller's `FLEET_CTX_*` record leads the remote line as an
  `export ...;` prefix, as for `fleet ssh`.
- **Outcomes.** Exit 0 is `ok`; ssh's own failure (exit 255) is
  `unreachable`; any other exit is `failed`. Each dial adds to the remote's
  stats, and its receipt names the auth route and never its value.
