# fleet remote

`fleet remote` keeps named connections to other fleet instances (design
#10393 D3, slice S2). It is in the full build only; `fleet-serve` and
`fleet-connect` answer with the usual stub (exit 69).

`fleet remote` records remotes and holds the dial; `fleet --on` (slice S3)
runs any fleet subcommand on one or more of them.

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
  connections (see [Promotion](#promotion)). Default false.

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
fleet remote promote <path> [--as ALIAS]
```

- `add` records a remote. An `ssh://` remote needs `--identity`, because a
  dial never trusts a host key on first use. An existing alias is refused
  unless `--replace` is given. `--auth` must be a valid secret route name.
- `remove` forgets a remote and its stats.
- `list` prints every remote: alias, endpoint, auth route (or `none`),
  whether an identity is pinned, `promotable` when set, and `via <path>`
  for a promoted remote.
- `show` prints one remote's record, its endpoint kind and its counters.
- `stats` prints calls, `ok`, `failed`, `unreachable` and `cancelled` counts, when the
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

## Running on remotes (`--on`)

```
fleet --on <selector> [--mode map|collect|any|some|first] [--only ok|failed] [--tee FILE] [--select EXPR] [--walk [--max-depth N]] <subcommand> [args]
```

`--on` comes first. The other fan-out flags may sit beside it or at the end
of the line (`fleet --on all sessions list --only failed`). After `--`,
everything is passed to the remote verbatim.

- **Selector.** `all`, an alias, a glob over aliases (`*` and `?`), a
  dotted path such as `B.C` (C as B knows it, run through B), or a comma
  list of these. Matches are deduplicated in order. An unknown alias,
  an empty part or a selector that matches nothing is a usage error (exit 2).
- **Dial.** Each target is dialled once, as described above. Secrets resolve
  before any connection opens; the dials then run in parallel.
- **Output.** One NDJSON line per target, as it finishes, on stdout:

  ```json
  {"schema_version":"fleet.result/v1","remote":"box-a","path":["box-a"],"depth":1,
   "outcome":"ok","exit":0,"latency_ms":41,"detail":null,"data":{...},"stderr":""}
  ```

  `data` is the remote's stdout parsed as JSON, or the raw text when it is
  not JSON, or `null` when it is empty. `outcome` is `ok`, `failed`,
  `unreachable` or `cancelled`.

- **`--only ok|failed`** keeps only those lines; `failed` keeps every
  outcome other than `ok`.
- **`--tee FILE`** writes the same lines to FILE as well.

| Mode            | Prints                                          | Stops early                                                    | Exit                                                      |
| --------------- | ----------------------------------------------- | -------------------------------------------------------------- | --------------------------------------------------------- |
| `map` (default) | each line as it arrives                         | never                                                          | 0 when every target is `ok`, else the first non-zero code |
| `collect`       | one JSON array of all lines at the end          | never                                                          | as `map`                                                  |
| `any` / `some`  | the first `ok` line; every line if none is `ok` | on the first `ok`, cancelling the rest                         | 0 when one target is `ok`, else the first non-zero code   |
| `first`         | each line as it arrives                         | on the first failed or unreachable target, cancelling the rest | as `map`                                                  |

"First non-zero code" means in arrival order: a `failed` target gives the
remote's exit code, `unreachable` gives 69 and `cancelled` gives 1. A
cancelled dial kills its ssh process and counts as `cancelled` in the stats.

## Projection (`--select`)

`--select EXPR` runs a jq filter over each line's `data` before the line
prints (slice S3b, using the jaq evaluator):

```
fleet --on 'box-*' kv get build-state --select '.status'
```

- One output replaces `data`; no output gives `null`; several give an
  array of them.
- The filter is compiled once, before any dial. A filter that does not
  parse, or names a filter that does not exist, is a usage error (exit 2).
- A filter that errors on one line (`.a.b` on a string, `error("...")`)
  marks that line `failed`, with exit 1, `data` null and the error as
  `detail`. The run goes on, and the line counts toward the mode's exit and
  stop rules like any other failure.
- `--only` filters on the outcome after projection.

## Walking (`--walk`)

`--walk` also runs the subcommand on each target's own remotes, and on
theirs, breadth first (design D5, slice S4):

```
fleet --on all --walk kv get build-state
```

- A child is asked for only after its parent answered `ok`: the parent
  runs `fleet remote list --json`, and each child is then dialled through
  the parent (`fleet --on <child> -- ...` on the parent), so the parent's
  own pinned identity and auth route are used for that hop.
- A child's line names it by its dotted path (`B.D`) and carries its real
  `path` and `depth`.
- `--max-depth N` (default 3) is the longest path dialled.
- Each machine runs once. A visited set is keyed by the expected identity
  (the host key or node ID), not the alias, so a second path to the same
  machine, or a loop back to one already reached, prints one line with
  outcome `duplicate`, `duplicate_of` set to the first path, and no dial.
  A `duplicate` line adds nothing to the exit code, and `--only` drops it.
- The modes hold across levels: `first` stops the walk at its first
  failure, `any` at its first success, and `collect` prints every level in
  one array.
- A hop that cannot reach the next one ends that target there: the line is
  `failed` (or `unreachable`) with `detail` naming the hop (`via B: ...`).

## Promotion

`fleet remote promote B.D [--as ALIAS]` makes B's connection D addressable
here as `D` (or ALIAS):

- It is allowed only when every record along the path is `promotable`:
  this fleet's record of B (B lets its connections be promoted) and B's
  record of D (that connection allows it). A refusal names the owner, for
  example "`B` does not let `C` be promoted".
- The promoted record keeps D's endpoint and identity, holds no auth
  route (the auth stays with B), and stores the real path `B.D`. Its dials
  go through B, and its result lines report `path` `["B","D"]` and
  `depth` 2: promotion changes addressing, not provenance.
- With A connected to B, B to C and D, where C refuses and D allows, A
  exposes `B`, `D`, `B.C` and `B.D`.
