# Built-in commands

The `fleet` binary has five always-compiled root built-in commands that belong to no domain: `init`, `session bind`, `version`, `capabilities`, and `help`. They are available in every build variant (`fleet`, `fleet-serve`, `fleet-connect`) because they describe the binary and its registry rather than any domain's work. Three additional release-workflow built-ins — `pre-release`, `release`, and `build` — sit beside them in `main.rs` (`release_cli.rs`) behind the `release` Cargo feature (answering with exit 69 `EX_UNAVAILABLE` when compiled without it), and a final root built-in, `git-credential`, sits beside them behind the `gh` feature (see their sections at the end of this chapter).

Two rules govern the five, without exception:

- **Built-ins take no arguments.** A trailing argument is a usage error naming it, exit 2 — never silently discarded. The one exception is a lone help flag: `fleet version --help`, `fleet capabilities --help`, and `fleet help --help` each print that built-in's own short usage and exit 0 (#13175) — the same leaf-verb convention as elsewhere in the binary. A help flag followed by anything else is still a usage error. `git-credential` stands outside this rule: the git credential protocol gives it exactly one operation argument (`get`, `store`, or `erase`) plus the shared cache flags, and its query arrives on stdin; a lone `fleet git-credential --help` prints its own usage and exits 0, like the leaf verbs.
- **Bare `fleet` is an error.** With no subcommand at all, the binary prints a missing-subcommand message and the full help to stderr and exits 2. `fleet --help`, `fleet -h`, and `fleet help` (exactly one word) print the registry help and exit 0. `fleet --version` and `fleet -V` print the short version form (see `version` below).

A domain an invocation cannot use answers with a stub on stderr and exit 69 (`EX_UNAVAILABLE`). There are four stub wordings, one per reason class: the domain is not in this build, the invocation name (`fleet-serve` / `fleet-connect`) narrowed the surface away, the `[domains]` table in fleet config disabled the domain on this host, or the domain is included but not yet implemented. Every stub's second line is `Enabled capabilities: <comma list>` (`none` when empty). Help marks unavailable domains inline — `[not in this build]`, `[narrowed out by this name]`, `[disabled by config]` — but prints the full registry on every variant: every build knows every domain.

Config resolution lives in one place (`fleet-config`): environment overrides (`FLEET_CONFIG`, `FLEET_BROKER_SOCKET`) beat the config file (`$FLEET_CONFIG`, else `${XDG_CONFIG_HOME:-~/.config}/fleet/fleet.toml`), which beats compiled-in defaults. A missing file is not an error; a malformed file — including unknown sections or keys — is a loud error on every path, never a silent fallback.

Sources: [fleet main.rs](https://github.com/developing-today/code/blob/main/pkgs/fleet/crates/fleet/src/main.rs), [fleet-registry](https://github.com/developing-today/code/blob/main/pkgs/fleet/crates/fleet-registry/src/lib.rs), [fleet-config](https://github.com/developing-today/code/blob/main/pkgs/fleet/crates/fleet-config/src/lib.rs), [fleet-proxy client](https://github.com/developing-today/code/blob/main/pkgs/fleet/crates/fleet-proxy/src/client.rs), [session state](https://github.com/developing-today/code/blob/main/pkgs/fleet/crates/fleet/src/session_state.rs), [git credential helper](https://github.com/developing-today/code/blob/main/pkgs/fleet/crates/fleet/src/gh/git_credential.rs).

## fleet init

```text
Usage: fleet init
```

| Flag     | Argument | Default | Meaning                                                                                                                                                                                         |
| -------- | -------- | ------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| _(none)_ | —        | —       | `init` takes no arguments and no flags. Any trailing argument is a usage error, exit 2. The identical command is also spelled `fleet proxy init`; both spellings resolve to one implementation. |

**Behaviour.** `fleet init` autostarts this host's fleet roles if they are not running, per the `[host]` manifest. It first runs session initialisation (see `session bind` below); a session error is exit 2 before any role work. The capability ladder applies before anything else: a build whose usable surface lacks `proxy-serve` can only stub `init`, exit 69.

The manifest resolution order is:

1. **`FLEET_HOST_CONFIG`** — a complete inline `[host]` manifest; wins outright. A manifest with no location is a loud error.
2. **`FLEET_LOCATION`** — names the location; roles come from the config file's `[host]` section only if the file's location matches, else from the built-in map.
3. **The config file's `[host]` section** — `location`, `init_mode`, and `[host.roles]`; the role set is exactly the key set of the roles table, and an unknown role name is a loud parse error, never silently ignored.

Only two built-in locations exist today; a future lab node provisions its own `[host]` section instead of growing the table:

| Location  | init_mode | Roles                                                      |
| --------- | --------- | ---------------------------------------------------------- |
| `sandbox` | spawn     | `proxy`, `secrets-broker`                                  |
| `laptop`  | systemd   | `laptop-agent`, `queue-broker`, `search`, `secrets-broker` |

The full `[host]` role vocabulary is five names — `proxy`, `queue-broker`, `secrets-broker`, `search`, `laptop-agent` — a superset of the serve roles (it includes `laptop-agent`, which is not a serve role).

- **Unknown location** (no manifest from any source, or a location with no roles): init reports state — every source consulted, plus detected hostname/OS/systemd for the report only (detection never selects roles) — starts nothing, and exits 69. It never guess-starts a role.
- **Manifest skips and the kill switch:** roles the manifest itself disables (`enabled = false`) are reported as skipped with their reason; then the `[domains]` gate is applied and wins over the manifest (the proxy role keys on the `proxy` domain, the daemon roles on `serve`).
- **`spawn` mode (sandbox):** spawn semantics exist for exactly two roles; any other role in a spawn manifest is reported and skipped, never spawned.
  - _proxy:_ probe the broker socket and say hello. A live broker (either protocol dialect) means status plus PATH-shim sync and out — a strict no-op: never a spawn, never a restart; init never fights an incumbent broker. Only an unanswered socket spawns `fleet serve proxy` detached, then reports what it started and syncs shims from the new broker's services map.
  - _secrets-broker:_ probe its Unix socket; a live answer means status and out. Otherwise spawn `fleet serve secrets-broker` detached (output appended to `secrets-broker.log` beside the socket) with `SECRETS_BROKER_BIND=127.0.0.1:4800` set explicitly — and the broker forces loopback itself when `FLEET_LOCATION=sandbox`, so the sandbox broker is loopback-only twice over. Init then waits (50 × 100 ms probes) for the socket to answer before reporting success.
- **`systemd` mode (laptop):** init never detached-spawns a daemon systemd owns. For each role it reports `fleet-<role>.service` state via `systemctl --user is-active`; an active unit is a no-op; an inactive but existing unit is started via `systemctl --user start`; a missing unit is reported and skipped, not an error; unavailable systemctl is a report, not a spawn. Always-on `fleet-<role>.service` daemons are separate from timed systemd timers (Surface 2), which are inventoried in `doc/fleet-schedule-registry.md`.

Exit codes: 0 ok (including the all-roles-already-running no-op) · 2 usage error or session-initialisation error · 69 capability stub, or unknown location (starts nothing).

```text
$ fleet init
proxy: running (broker socket answers; shims synced)
secrets-broker: running (socket answers)
$ echo $?
0
```

## fleet session bind

```text
Usage: fleet session bind [--session-id ID] [--force]
```

| Flag           | Argument   | Default                  | Meaning                                                                                                                                                                                                   |
| -------------- | ---------- | ------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--session-id` | session id | resolved (see Behaviour) | The explicit session identity to validate and persist. Both `--session-id ID` and `--session-id=ID` spellings are accepted; at most one value — a second value is the usage error shown in the help dump. |
| `--force`      | —          | off                      | Remove the worktree marker without validating it before resolving, so a dead binding can be replaced in place (#14454). May precede or follow `--session-id`; a second `--force` is a usage error.        |

**Behaviour.** `fleet session bind` validates and persists this worktree's session identity. The identity is an OpenCode session id of the form `ses_` followed by ASCII letters and digits — anything else fails closed.

Resolution precedence: the explicit `--session-id` → `$FLEET_SESSION_ID` → the OpenCode environment → the worktree's marker file. The marker is a plain one-line file `.fleet-session-id` at the git worktree root, so each worktree retains its own active session association. A marker is used only when the session is **live** — checked against the OpenCode server's session endpoint; a stale marker (ended or unverifiable session) is an explicit error naming the file and the id, never a silent fall-through, and an unavailable server is not proof a recorded session is live. The liveness check also answers false in builds without the session probe, so a marker that merely cannot be verified is never removed on its own: only an explicit `--force` clears it, and the operator asserts the recorded session is gone when they pass it.

A successful bind sets `FLEET_SESSION_ID` for fleet's child processes and persists the identity to the marker, so a later bare invocation in the same worktree resolves the same session. Every domain invocation runs this initialisation (with no explicit id) before dispatch; `fleet init` runs it explicitly. A worktree whose marker names an ended session blocks every domain invocation until the marker is removed or rebound — `fleet session bind --force` does that in place from inside the worktree, then resolves (and persists) any supplied or inherited identity, or nothing when there is none.

Exit codes: 0 ok · 2 usage error, malformed session id, stale/unverifiable marker, or a marker that could not be removed.

```text
$ fleet session bind --session-id ses_01J9EXAMPLE0000000000000
session bound: ses_01J9EXAMPLE0000000000000 (worktree marker .fleet-session-id)
$ fleet session bind --session-id not-a-session
fleet session: invalid session id 'not-a-session' (expected ses_ followed by letters/digits)
```

## fleet version

```text
Usage: fleet version
```

| Flag     | Argument | Default | Meaning                                                                                                                                   |
| -------- | -------- | ------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| _(none)_ | —        | —       | `version` takes no arguments. `fleet version --help` is a usage error, exit 2. The short form is spelled `fleet --version` or `fleet -V`. |

**Behaviour.** `fleet version` prints five lines; the short `--version` / `-V` form prints only the first two:

```text
fleet 0.1.0
Build: fleet [(invoked as <name>; surface narrowed to the <variant> profile)]
Derived version: 0.1.0-dev+gb8bbcc0
Source rev: b8bbcc0c49564ab31db8d58b026b67532db9491e
Enabled capabilities: proxy-connect, proxy-serve, … (usable set, registry order)
```

The fields are: the workspace **version**; the **build** name — `fleet`, `fleet-serve`, or `fleet-connect`, derived by matching the _compiled_ capability set against the variant sets (an unrecognised compiled set falls back to the plain build name) — with the profile annotation when the invocation name narrowed the surface; the **derived version** (the `0.1.0-dev+g<rev>` form); the **source rev** (the full commit SHA the build was cut from); and the **enabled capabilities** — the _usable_ set (compiled ∩ profile ∩ `[domains]` enables), comma-joined in registry order, or `none`. The values above are the reference build's, as captured in the capabilities dump.

There are 27 capability atoms, in registry order: `proxy-connect, proxy-serve, proxy-raw-splice, queue, queue-broker, secrets-broker, search, search-serve, dispatch, dispatch-test, laptop-agent, secrets, gh, bridge, agent, commander, laptop-http, laptop-ssh, laptop, cert, actions, orgs, kv, id, tools, mcp-serve, remote`. `proxy-connect` is unconditional — present in every variant. The three build variants are: Full (`fleet`, all 27), Serve (`fleet-serve`: `proxy-connect, proxy-serve, proxy-raw-splice, queue-broker, secrets-broker, search-serve, secrets` — daemon roles plus proxy, no working-seat clients), and Connect (`fleet-connect`: `proxy-connect, proxy-raw-splice` only). Invoking the binary under a hyphenated name selects that profile as a ceiling; profiles can only narrow, never widen. An unknown invocation name is a usage error, exit 2, naming the expected names.

Exit codes: 0 ok · 2 usage error (any argument, including `--help`).

```text
$ fleet version
fleet 0.1.0
Build: fleet
Derived version: 0.1.0-dev+gb8bbcc0
Source rev: b8bbcc0c49564ab31db8d58b026b67532db9491e
Enabled capabilities: proxy-connect, proxy-serve, proxy-raw-splice, queue, queue-broker, secrets-broker, search, search-serve, dispatch, dispatch-test, laptop-agent, secrets, gh, bridge, agent
```

## fleet capabilities

```text
Usage: fleet capabilities
```

| Flag     | Argument | Default | Meaning                                                                                  |
| -------- | -------- | ------- | ---------------------------------------------------------------------------------------- |
| _(none)_ | —        | —       | `capabilities` takes no arguments. `fleet capabilities --help` is a usage error, exit 2. |

**Behaviour.** `fleet capabilities` prints the registry for agents as pretty-printed JSON:

```json
{
  "build": {
    "name": "fleet",
    "version": "0.1.0",
    "derived_version": "0.1.0-dev+gb8bbcc0",
    "source_rev": "b8bbcc0c49564ab31db8d58b026b67532db9491e",
    "invoked_as": "fleet",
    "profile": null
  },
  "capabilities": ["…"],
  "compiled_capabilities": ["…"],
  "domains": [{ "name": "queue", "summary": "…", "aliases": ["repo-queue"], "capabilities": ["queue"], "available": true, "state": "available" }]
}
```

Per-domain `state` is one of `available`, `not-in-build`, `narrowed-by-name`, `disabled-by-config` (the four reason classes behind the exit-69 stub), and `available` is exactly `state == "available"`. Note the two distinct capability lists: `capabilities` is what this _invocation_ can use; `compiled_capabilities` is what the _binary_ was built with — their difference is the profile/config narrowing. In the reference build both are the full 24 and every domain is `available`. One registry quirk: the `shell` domain's capability list is `["agent"]` — there is no `shell` capability atom; shell rides on the agent capability.

Exit codes: 0 ok · 2 usage error (any argument, including `--help`).

```text
$ fleet capabilities | head -20
{
  "build": {
    "name": "fleet",
    "version": "0.1.0",
    "derived_version": "0.1.0-dev+gb8bbcc0",
    "source_rev": "b8bbcc0c49564ab31db8d58b026b67532db9491e",
    "invoked_as": "fleet",
    "profile": null
  },
  "capabilities": [
    "proxy-connect",
    "proxy-serve",
    "proxy-raw-splice",
    "queue",
    …
```

## fleet help

```text
Usage: fleet help [domain]
```

| Flag                    | Argument    | Default       | Meaning                                                                                                                                                                                                                            |
| ----------------------- | ----------- | ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<domain>` (positional) | domain name | full registry | With no argument, prints the full registry help (identical to `fleet --help`). With one domain name, prints that domain's help. A second argument is rejected. `fleet help --help` is an error: there is no domain named `--help`. |

**Behaviour.** `fleet help` with no argument prints the full registry: `fleet 0.1.0 — one multicall binary for the fleet's tools`, the usage lines, all 27 domains with summaries and argv0 aliases, the five built-in commands, and the note that a domain this invocation cannot use answers with a stub and exit code 69. `fleet help <domain>` prints the domain's registry help: summary line, `Usage: fleet <domain> <command> [args...]`, argv0 aliases, the command list, and a status line whose wording is per-domain and capability-aware. An unknown name is a usage error: `error: no domain named '<name>' — run 'fleet --help' for the registry`, exit 2. Domain help is registry data and renders identically on every build, with unavailable domains marked — help never stubs.

Exit codes: 0 ok · 2 unknown domain name or extra argument.

```text
$ fleet help queue
fleet queue — Repo work queue: enqueue, claim, and complete tasks through the queue broker.

Usage: fleet queue <command> [args...]
Aliases (argv0): repo-queue
Commands: validate, enqueue, list, meta, claim, release, lane, bind, heartbeat, checkpoint, reprioritize, resume-update, manual-only-update, park, wake, block, unblock, dep-recheck, quarantine-recheck, repair, resolution-backfill, cancel, revive, fail, complete, verify-disposition, timeline, history, staleness, lane-share, needs-user, show, note, link, models, health, signal, fallback, dispatch, session, surfaces, outbox, stack
Status: included in this build
```

## fleet pre-release, fleet release, and fleet build

```text
fleet pre-release [args...]
fleet release [args...]
fleet build [args...]
```

These three root built-ins live in `crates/fleet/src/release_cli.rs` behind the `release` Cargo feature (backed by `fleet-release`):

- **`fleet pre-release`** — mint `-dev.N+meta` prerelease tags only (spec §7.2).
- **`fleet release`** — promote or release verified units with atomic tags and ledger records.
- **`fleet build`** — stamp a derived local build version (`R-PRE-5`; no local compile).

When `fleet` is built without the `release` feature, each command prints `fleet <cmd>: unavailable in this build (missing 'release' feature)` to stderr and exits `69` (`EX_UNAVAILABLE`).

## fleet git-credential

```text
Usage: fleet git-credential [--cache-addr <addr>...] [--no-cache] <get|store|erase>
```

| Flag / argument       | Argument  | Default            | Meaning                                                                                                                                                                                                 |
| --------------------- | --------- | ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--cache-addr`        | address   | config (see below) | Token-cache daemon address for this call; repeatable, `--cache-addr=<addr>` also accepted. Wins over `FLEET_GH_CACHE` and the config file — the same cache-flag grammar the `gh` domain's verbs accept. |
| `--no-cache`          | —         | off                | Skip the token cache entirely: resolve every credential in-process.                                                                                                                                     |
| `<get\|store\|erase>` | operation | —                  | Exactly one operation, after the cache flags. Anything else — a missing operation, a second one, an unknown word — is a usage error, exit 2. A lone `--help` / `-h` prints the usage above and exits 0. |

**Behaviour.** `fleet git-credential` is the git credential helper over the `gh` token rotation (#16577), routed in `main.rs` as a root built-in like `session`, not as a domain — git invokes it directly as the credential helper, and the rotation it walks is the gh domain's own (see [fleet gh](gh.md)). It exists because upstream `gh auth git-credential` offers the single credential gh resolves as active, with no rotation and no repo-visibility check: when that credential cannot see the target repo, plain `git fetch` / `git push` dies with `Repository not found` while `fleet gh` on the same seat works.

Git runs the helper as `fleet git-credential <operation>` with the query on stdin: `key=value` lines (`protocol`, `host`, `path`, or a single `url` that stands in for the components) ended by a blank line or EOF. The operations:

- **`get`** — the only operation that answers. Fleet credentials exist only for `https` + `github.com`: any other protocol or host is declined with an empty answer and exit 0, so git asks the next helper (or prompts) and the helper can sit in a global git config. For a GitHub query, `get` walks the rotation sources in the gh order, resolving each candidate fresh (through the token cache unless `--no-cache`). When the query names a target repo — the first two `path` segments, a trailing `.git` dropped, both segments plain GitHub names — each candidate is checked with `GET /repos/{owner}/{repo}` under its token: a 200 proves the credential can see the repo and it is offered; a 404 proves it cannot (GitHub answers 404 for a repo the token cannot see, exactly the skip condition) and the walk continues to the next candidate; any other outcome — rate limit, 5xx, transport failure — proves nothing, and a credential is **never skipped on a guess**, so it is offered. A query that names no repo cannot be checked, so the first resolvable credential is the answer. If every resolvable candidate provably cannot see the repo, the first resolvable one is offered anyway, so git reports the refusal itself rather than a helper invention. The answer echoes the query's protocol and host, with `username=x-access-token` and the token as the password — the shape GitHub accepts for OAuth and installation tokens alike. No credential value is ever printed, logged, or recorded; `FLEET_GH_TRACE=1` names each attempt's token _source_ (never a value) on stderr, as with `fleet gh`.
- **`store` / `erase`** — no-ops that drain stdin and exit 0. Fleet keeps no credential store of its own; every `get` resolves fresh from the rotation, so there is nothing to store and nothing to erase.

Seats configure it in place of `gh auth git-credential` (the canonical seat gitconfig in hatch-personal `configs/gitconfig` carries this):

```ini
[credential "https://github.com"]
    helper = !fleet git-credential
    useHttpPath = true
```

`useHttpPath` is what lets git tell the helper which repo a query is for; without it the helper cannot check visibility and offers the first resolvable credential, as `gh auth git-credential` does.

Exit codes: 0 ok (including a declined non-GitHub query and the `store` / `erase` no-ops) · 2 usage error · 3 no token source could be resolved (the provider errors are named on stderr, value-free — the same unresolved exit shape as the `gh` domain).

## fleet --on

Root-level remote execution dispatch (`main.rs`, design #10393 D4, slice S3):

```text
Usage: fleet --on <target> <command...>
       fleet --on=<target> <command...>
```

Checks the `remote` domain capability before dispatching to `remote::run_on`. If `remote` is unavailable in the current build or disabled by config, `fleet --on` prints the standard unavailability stub on stderr and exits `69` (`EX_UNAVAILABLE`). Full targeting rules and flags live in [fleet remote](remote.md).

Note on version channels: `fleet --version` and `fleet -V` emit both the crate version and the `Derived version:` line baked at build time from `FLEET_DERIVED_VERSION` (alongside `FLEET_SOURCE_REV`).

Next: the queue domain itself, starting with [fleet queue: core verbs](queue-core.md).
