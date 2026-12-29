# fleet gh

`fleet gh` is the real `gh` CLI, passed through under a rotating fleet token. Four argument vectors are **shadow subcommands** (`tiers`, `cache-serve`, `cache-status`, `closures`), and eight more are the **`sync-*` sync verbs**, which rewrite to canonical `gh` calls and then run through the same machinery as a hand-written call; every other argument vector passes through to the real `gh` unchanged.

See also [The gh passthrough](../concepts/gh.md).

## The passthrough (any other arguments)

```
fleet gh <args...>
fleet gh --raw <args...>
```

| Flag               | Argument | Default                     | Meaning                                                                                                                                        |
| ------------------ | -------- | --------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `--raw`            | —        | off (also `FLEET_GH_RAW=1`) | First-class bypass: exec the real `gh` directly with the caller's ambient credentials; no token resolved or injected, no rotation or failover. |
| _(all other args)_ | —        | —                           | Passed to the real `gh` binary unchanged. `FLEET_GH_BIN` selects the binary, default `gh`.                                                     |

### Behaviour

Before each attempt, one token is resolved by name through the fleet secrets chain and exported as `GH_TOKEN` **for that attempt only**. Attempts are _captured_ (piped), not streamed, because the failure text is what classifies a failover; the caller sees the final attempt's stdout, stderr, and exit code **byte-exact** as `gh` produced them. Attempts are silent by default; `FLEET_GH_TRACE=1` names each attempt's token _source_ (never a value) on stderr. Tokens are never printed, logged, or written to a file; provider errors name source and stage only. The audit log redacts secret-carrying arguments (`gh secret set` bodies, `Authorization` headers) in its copy only.

**Rotation order** (source behaviour):

1. **Fleet App installations** — "developing.today fleet", App ID **5612056** (`FLEET_GH_APP_ID` may override). Private key by secret name `github-app.developing-today-fleet.private-key`. Default owners, in order: `developing-today`, `developing-today-forks`, `dezren39`.
2. **developing.today App installations** — App ID and key both by name (`kaneo.github-app-id`, `kaneo.github-app-private-key`). Default owners: `developing-today`, `dezren39`.
3. **developing-today-backup App installations** — by name (`github-app.backup-app-id`, `github-app.backup-private-key`). Default owner: `developing-today`.
4. **Personal** — the `gh` OAuth token, parsed out of the broker secret named `github-cli.hosts-yml` (the hosts.yml file itself, stored by name; the parser extracts its `oauth_token`). Tried last: the final fallback, not the first identity used.

Known discrepancy: the help summary's "the developing.today App's installations, then personal last" understates the source — there are **three** Apps in a fixed order (fleet → developing.today → backup), each expanded over its owners, with the personal token last.

Mechanics per App leg: the private key is resolved by name; an RS256 JWT is signed with the system `openssl`, the key passed over an inherited fd — never written to disk, never in argv; the owner's installation is resolved live from `GET /app/installations`, paginated at 100/page. **Hint-first:** when the call names a repo or org, that owner's installation moves to the front of _each_ App leg, because an installation token only sees its own installation's scope. Controls: `FLEET_GH_ORDER` (comma list fixing the rotation exactly: `personal`, `app:<owner>`, `devtoday:<owner>`, `backup:<owner>`), `FLEET_GH_APP_OWNERS` / `FLEET_GH_DEVTODAY_OWNERS` / `FLEET_GH_BACKUP_OWNERS` (comma lists replacing an App's default owners). Persistent form (code#10311 ask (a)): `[gh] order` (TOML array, same grammar) and `[gh.owners] app/devtoday/backup` (TOML arrays; empty disables that App) in `fleet.toml` — env beats the file per process, the file beats the compiled-in defaults.

**Failover triggers.** A failed attempt's combined stdout+stderr is classified:

| Class          | Trigger strings (case-insensitive)                                                                                                                                                                                                       | Retry?               |
| -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| RateLimit      | `rate limit`, `rate_limit`, `too many requests`, `http 429`                                                                                                                                                                              | Yes — any call       |
| Permission     | `missing required scopes`, `insufficient_scopes`, `resource not accessible`, `not accessible by integration`, `not accessible by personal access token`, `this endpoint requires you to be authenticated`, `bad credentials`, `http 401` | Yes — any call       |
| NodeResolution | `could not resolve to a node`                                                                                                                                                                                                            | Read-only calls only |
| Other          | anything else                                                                                                                                                                                                                            | Read-only calls only |

The rule: a **write is only repeated under a fresh token when the failure proves GitHub refused the request before processing it** — rate-limit and permission/scope rejections are both pre-execution refusals. Node-resolution is explicitly not one: GraphQL executes mutation fields serially, so a batched mutation may already have run an earlier field before a later field's node fails to resolve; replaying would duplicate the part that landed. Any other write failure is returned as-is. Reads repeat on any failure class. A token _provider_ failure skips that source silently (named under trace) and the rotation continues; if no attempt produced output, the caller gets the provider errors and exit 3. If the last failover has no successor, the caller is shown the real `gh` failure, not a summary.

Two wrappers sit in front of the rotation:

- **Close guard:** `issue close` and `issue edit --add-label status:done` are refused (exit 2, never reaching the rotation) when the queue broker has a claimed or parked task bound to that repo#issue, unless the bound task's completion record (a `fleet-closure/v1` record carrying its task id) is presented with the wrapper-only flag `--completion-record <path>`, stripped before `gh` runs. The queue query **fails open** — a broker outage must not block every close.
- **Metadata create path:** `issue create` / `pr create` bodies are stamped with the fleet Metadata block before the rotation runs, and the full record is inserted into the metadata store after a successful create; a malformed caller block refuses the create before any write; a failed insert never loses the item (reported on stderr, ingestion heals it). Controls: `FLEET_METADATA_DB`, `FLEET_GH_STAMP_KEY_ID` (key material by name from the secrets broker).

### Exit codes

- The final attempt's `gh` exit code, byte-exact.
- `2` — close-guard refusal, or a malformed metadata block on a create.
- `3` — no token source produced an attempt (provider errors reported).

### Example

```console
$ fleet gh api rate_limit --jq '.rate.remaining'
```

Runs the real `gh` under the first rotation token that succeeds, failing over on a rate-limit or permission refusal.

## fleet gh tiers

```
fleet gh tiers [--all]
```

| Flag    | Argument | Default | Meaning                                                                                    |
| ------- | -------- | ------- | ------------------------------------------------------------------------------------------ |
| `--all` | —        | off     | List every installation of each built-in and configured App, then probe each and personal. |

### Behaviour

Without `--all`, probes each source in the configured token rotation and prints its core and GraphQL rate-limit headroom. With `--all`, enumerates every installation of each built-in and configured App, including owners omitted from the rotation lists, then probes those installations and the personal token. App installation lists are paginated; the per-installation probes can make `--all` take longer when an App has many installations. Both forms print labels and rate-limit numbers only; token values never leave the provider.

Help: `fleet gh tiers --help` prints the verb's own usage and exits 0. `--all` is the only supported flag; any other argument is a usage error naming it.

### Exit codes

- `0` — every source answers.
- `3` — any source is down, including an App installation-list failure in `--all` mode.

### Example

```console
$ fleet gh tiers
$ fleet gh tiers --all
```

The first command prints headroom for the configured rotation. The second prints per-installation headroom for every built-in and configured App, followed by the personal token.

## fleet gh cache-serve

```
fleet gh cache-serve [--bind <addr>]
```

| Flag     | Argument | Default                                      | Meaning                                                                                                |
| -------- | -------- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `--bind` | `<addr>` | `FLEET_GH_CACHE_BIND`, else `127.0.0.1:4802` | Daemon bind address. `--bind` beats the env, which beats the default; a bind without a port gets 4802. |

### Behaviour

Runs the credential/token cache daemon in the foreground (port **4802** — the next port after the queue broker's 4801). It caches four things, **memory-only, single-flight minting** (concurrent requests for one key block on the in-flight mint):

| Entry kind                 | TTL                                                                         |
| -------------------------- | --------------------------------------------------------------------------- |
| Secret resolutions         | 60 s                                                                        |
| App JWTs                   | within their expiry, minus a 60 s skew                                      |
| Installation tokens        | until shortly before `expires_at`, minus the same 60 s skew, floored at 1 s |
| Per-App installation lists | 300 s                                                                       |

Nothing is written to disk; a restart is a cold cache, never a stale one. The wire is newline-delimited JSON over TCP, protocol version 1 — a daemon that does not know a request's version answers `{ok: false, …}` rather than guessing. Every normal `fleet gh` call resolves through the cache chain in Drew's stated order (2026-11-30; #17141 item 3, landed by PR #17177): **localhost daemon → Cloudflare tier → laptop daemon → in-process** (the laptop leg is the proxy's reach target at the same port; `[gh] cache_local` / `cache_laptop` in config, `FLEET_GH_CACHE` env beats both; the Cloudflare tier is the fleet-hosted Worker's gh door, configured by `[gh] cache_cf_url`, inserted ahead of the laptop leg); with no tier answering it resolves in-process over the _same_ cache implementation and says so on stderr ("resolving in-process").

### Exit codes

- `0` — clean exit.
- `2` — usage.
- `69` — capability unavailable.

### Example

```console
$ fleet gh cache-serve
```

Runs the cache daemon in the foreground on 127.0.0.1:4802.

## fleet gh cache-status

```
fleet gh cache-status
```

| Flag | Argument | Default | Meaning                          |
| ---- | -------- | ------- | -------------------------------- |
| —    | —        | —       | Takes no arguments and no flags. |

### Behaviour

Probes the configured cache daemons and prints each one's snapshot — entry counts by kind, hit/miss counters, soonest expiry. Key names and values never leave the daemon; counts only.

### Exit codes

- `0` — at least one daemon answered.
- `2` — usage (trailing argument).
- `3` — **no daemon answered**.

### Example

```console
$ fleet gh cache-status
```

Prints counts-only snapshots for each configured cache daemon.

## fleet gh closures

```
fleet gh closures [<item>]
```

| Flag                            | Argument       | Default | Meaning                                                       |
| ------------------------------- | -------------- | ------- | ------------------------------------------------------------- |
| `<item>` (positional, optional) | item reference | —       | Filter the closure log to one item. This verb takes no flags. |

### Behaviour

Reads back the closure log. The policy layer behind it: `issue|pr close|reopen` through the rotation must carry a `--reason` from the taxonomy — `implemented`, `superseded`, `cancelled`, `started-incorrectly` — enforced with the policy error "Please give a reason. This is required by policy." The reason is written into the close comment, and every successful close or reopen appends one `fleet-closure/v1` JSON-line record to `closure-records.jsonl` in the fleet state directory (backed up with it); `closures` prints the log, optionally filtered to one item. Each record carries a non-null `binding.run_id` (#19493): an inherited `FLEET_RUN_ID` is preserved, and a missing one is minted uniquely for that closure operation. A close whose only reason carrier is the composed comment itself (fleet's own generated arguments re-entering a fleet, #16150) is accepted: the reason, free text and successor are recovered from the comment's exact composed shape and re-validated as usual.

Close/reopen calls require an explicit item number or URL. In particular, `fleet gh pr close` and `fleet gh pr reopen` do not infer the current branch's PR as native `gh` does: missing selectors are refused before invoking `gh`, so they cannot bypass reason enforcement or closure attribution. Use, for example, `fleet gh pr close 123 --reason cancelled`.

Help: `fleet gh closures --help` prints the verb's own usage and exits 0.

### Exit codes

- `0` — ok.
- `2` — usage.

### Example

```console
$ fleet gh closures
```

Prints the full `fleet-closure/v1` closure log, one JSON record per line.

## fleet gh sync-* — the queue/GitHub sync verbs

```
fleet gh sync-labels --repo OWNER/REPO <issue|pr> <number>
fleet gh sync-view --repo OWNER/REPO <issue|pr> <number>
fleet gh sync-comment --repo OWNER/REPO <issue|pr> <number> --body TEXT | --body-file PATH
fleet gh sync-issue-create --repo OWNER/REPO --title TITLE (--body TEXT | --body-file PATH) [--label LABEL]...
fleet gh sync-issue-get --repo OWNER/REPO <number>
fleet gh sync-labels-add --repo OWNER/REPO <number> --label LABEL [--label LABEL]...
fleet gh sync-label-ensure --repo OWNER/REPO --label LABEL --color COLOR --description TEXT
fleet gh sync-issue-close --repo OWNER/REPO <number> --reason REASON
```

| Verb                | Canonical call it rewrites to                                                                                       |
| ------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `sync-labels`       | `<issue\|pr> view <n> --repo R --json labels --jq [.labels[].name]` — the item's label names, JSON list             |
| `sync-view`         | `<issue\|pr> view <n> --repo R --json labels,state,title`                                                           |
| `sync-comment`      | `<issue\|pr> comment <n> --repo R --body T`                                                                         |
| `sync-issue-create` | `issue create --repo R --title T --body B [--label L]...`                                                           |
| `sync-issue-get`    | `api repos/R/issues/<n>` — one issue's API JSON                                                                     |
| `sync-labels-add`   | `issue edit <n> --repo R --add-label L...`                                                                          |
| `sync-label-ensure` | `label create L --repo R --color C --description D --force` — create the label, or update it when it already exists |
| `sync-issue-close`  | `issue close <n> --repo R --reason REASON`, where REASON is a fleet closure reason (below)                          |

### Behaviour

The recurring scripted flows — pm-stack dispatch's gh fallback, the opencode claimant's label reads and agent notes, launch_one's hard-stop check and launch notes, and the other job-body flows named by #9016 — used to compose raw `gh issue` / `gh pr` argument lists at every call site. The sync verbs give those callers one typed surface instead (#10973, step 2.2 of #9016). Real `gh` has no `sync-*` verbs, so intercepting them cannot shadow a passthrough call.

Each verb declares its whole command line (the #3352 operator-script contract) and validates it strictly: any token the verb did not declare is a usage error, and every verb takes `--repo OWNER/REPO`. The rewrite is applied in `gh::run` before the close guard, the closure layer and the metadata create path see the arguments, so a sync call inherits the token rotation, the retry-safety rule, value-free errors and the audit trail exactly as a hand-written passthrough call does — and the caller's stdout contract is gh's own output, byte-exact, because the final attempt's output is never wrapped.

`--body-file` is read by this layer and substituted as `--body`, so the canonical call is identical whichever form the caller used; an unreadable file refuses the verb before any GitHub write. Errors name the verb, the flag and the stage only — never a body, a token, or any other value the caller passed.

`sync-issue-close` deliberately speaks the fleet closure taxonomy (#9221 — `implemented`, `superseded`, `cancelled`, `started-incorrectly`), not gh's `--reason` state-reason spellings: the canonical call it rewrites to is the closure layer's own input shape, so the close carries its reason comment and closure record like every other fleet close. An unknown reason is refused before any write, with the valid reasons named.

### Exit codes

- `2` — usage: an undeclared token, a missing required flag, an unreadable `--body-file`, or an unknown closure reason on `sync-issue-close`.
- Otherwise the rewritten call's exit codes, exactly as the passthrough's.

### Example

```console
$ fleet gh sync-labels --repo developing-today/code issue 10973
```

Prints the issue's label names as a JSON list.

## fleet git-credential (root built-in)

Not a `gh` subcommand: `fleet git-credential <get|store|erase>` is a root built-in (routed in `main.rs` beside `session`, built with the `gh` feature) that implements the git credential protocol over this domain's rotation, so plain git gets the same skip-and-try-next failover as `fleet gh` — a candidate that provably cannot see the target repo (the repos API answers 404 for it) is skipped, and a credential is never skipped on an inconclusive check. Seats configure it as git's credential helper for github.com in place of `gh auth git-credential`. Full contract: [Built-in commands](builtins.md#fleet-git-credential).

## Audit and Cloudflare cache environment variables

| Variable                       | Default                                | Meaning                                                                                                                                       |
| ------------------------------ | -------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `FLEET_GH_AUDIT`               | off                                    | Set to `1` (or set `FLEET_GH_TRACE=1`) to append JSONL audit records for non-read `fleet gh` calls (`#9177`).                                 |
| `FLEET_GH_CALLER`              | `unknown`                              | Component or session attribution recorded in the `caller` field of each audit log entry.                                                      |
| `FLEET_GH_AUDIT_FILE`          | `$HOME/.fleet/gh-audit.jsonl`          | Destination JSONL file for durable `fleet gh` write-audit entries.                                                                            |
| `FLEET_GH_CACHE_CF_URL`        | `[gh] cache_cf_url`, else unset        | Per-process override for the Cloudflare tier-3 token endpoint base URL (`<url>/token`, `#16826`); unset everywhere skips the Cloudflare tier. |
| `FLEET_GH_CACHE_CF_TOKEN_NAME` | `[gh] cache_cf_token_name`, else unset | Per-process override for the `fleet-secrets` name of the Cloudflare tier-3 bearer token (name only; resolved at call time).                   |

## Related: scheduled GitHub automations and registry

Scheduled GitHub Actions workflows and recurring fleet jobs that run through `fleet gh` (including `sync-*` sweeps and closure audits) are tracked in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md). Update that registry alongside any changes to scheduled GitHub workflows or recurring `fleet gh` jobs.
