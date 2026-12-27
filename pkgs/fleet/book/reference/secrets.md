# fleet secrets

`fleet secrets` resolves secrets **by name**: the broker legs first — with the Cloudflare secrets door between them when it is configured (#17181) — then Bitwarden. The embedded Bitwarden SDK and 1Password Connect read legs are opt-in; their existing CLI paths remain fallbacks. Secret values are never printed anywhere except `get`'s stdout, never logged, and never written to a file by this domain. For the broker itself — its cache, refresh, and serving gate — see [Secrets and the secrets broker](../concepts/secrets.md) and the `secrets-broker` role in [fleet serve](serve.md).

The platform rule is that secrets are resolved by name through the fleet-secrets chain only; no domain shells out to `bws` or reads a token file on its own.

Writes exist at two levels. At the library level, fleet-secrets' `BwsStore` stores a value under a name through `bws secret create` (replacing any existing secret of that name, then verifying by reading it back), into the Bitwarden project named by `$FLEET_BWS_PROJECT_ID` or `[secrets] bws_project_id`; [`fleet bridge exchange`](bridge.md#fleet-bridge-exchange) calls it to put a freshly minted per-agent credential under its name during bootstrap enrolment. At the verb level, `fleet secrets set` writes one store and `fleet secrets put` writes both stores (their sections are below). The broker remains a read-through cache.

## The resolution chain (shared context)

`get` walks this chain in order:

1. **Broker leg(s) first.** Where the secrets broker's own socket answers (the laptop), a direct source speaks `GET /secret/<name>` over that Unix socket directly. Elsewhere (the sandbox), a broker source makes a **framed exchange through the session broker** to port 4800: the request names the token _file_ (`[secrets] token_file`, default `~/tools/secrets-broker-token`); the session broker reads the file per request and sends its contents as `X-Agent-Token` — fleet only ever names the file; the value never transits fleet's own memory on this leg.
2. **Cloudflare door leg (when configured)** — between the direct leg and the session-broker leg: an HTTPS `GET /v1/secrets/lookup?name=<name>` against the secrets door of the fleet-hosted Worker (#17180, wired in #17181), answered from its Cloudflare-side store and authenticated with the door-scoped service token read from the file `[secrets] cloudflare_door_token_file` names — a path resolved under `$HOME` like the broker token file, so home-relative with no `~` expansion (fleet-secrets reads that file itself; the value is held in memory only, for the one request). The base URL is `[secrets] cloudflare_door_url`, defaulting to the fleet-hosted Worker. The per-attempt ceiling on one door exchange (connect + write + read) is `[secrets] cloudflare_door_timeout_secs`, defaulting to 30s — the historical compiled-in 10s sat below measured seat-to-Cloudflare latency (14-25s+, 2026-12-02) and made the leg permanently ineffective (#19391); the `FLEET_SECRETS_DOOR_TIMEOUT_SECS` environment variable overrides the config value, and `0` is rejected at config load. A `found: false` answer is a fall-through, not a definitive absence (the store is a synced copy); a non-200 answer fails the leg as unavailable. The leg is absent unless its token file is configured, and it counts as a broker leg for the cache bypasses below. Its source name is `cloudflare-secrets-door`.
3. **Embedded Bitwarden SDK read (when enabled)** — the SDK authenticates with the machine-account access token, lists identifiers for `[secrets] bws_organization_id` (or the selected project), and bulk-fetches/decrypts the matching secret in-process. `[secrets] bws_embedded_read` defaults to `false`; when enabled, each SDK attempt is bounded at **15 s**. SDK errors are reduced to fixed, value-free diagnostics and fall through to the CLI leg. This leg is compiled into Fleet's full and serve profiles but remains off at runtime by default.
4. **`bws` CLI fallback** — `bws secret list` to find the id for the name, then `bws secret get` for that one name. (That list+get shape is now the client's alone: the broker's own refresh fills its cache with the single list call — see [Secrets and the secrets broker](../concepts/secrets.md).) Every one of these subprocess waits is bounded at **10 s** per invocation, and the `bws --version` probe at **5 s**, so a wedged child fails the leg instead of hanging it. The fallback carries its own credential: the `BWS_ACCESS_TOKEN` env var when non-empty, else the on-disk machine-account token file, handed to the `bws` child via its environment.
5. **Embedded 1Password Connect read (when enabled)** — a direct, bounded read from the configured Connect server using its bearer-token file. It uses the selected vault and field and falls through when Connect cannot answer.
6. **`op` CLI fallback** — the existing 1Password read path, where a vault is named or a service-account token discovers exactly one visible vault.

### Embedded BWS SDK configuration

The optional read leg is enabled only when both settings are present:

```toml
[secrets]
bws_embedded_read = true
bws_organization_id = "<organization-uuid>"
```

The official Bitwarden Rust SDK is currently a beta release. This integration is contained by an explicit runtime opt-in, read-only access, value-free fixed diagnostics, and fall-through to the existing `bws` CLI. The organization ID is public routing metadata; credentials continue to come from the existing `BWS_ACCESS_TOKEN` environment variable or machine-account token file. The SDK leg respects a Bitwarden `--vault` project selection. With the flag absent/false, the historical broker → CLI → 1Password chain is unchanged. See the [official SDK documentation](https://bitwarden.com/help/secrets-manager-sdk/).

### Embedded 1Password Connect read

The Connect REST read source is off by default and runs before the existing `op` CLI fallback when enabled:

```toml
[secrets]
op_connect_read = true
op_connect_url = "https://connect.example"
op_connect_token_file = ".config/1password/connect-token"
op_vault = "Fleet"
```

The token file path is resolved under `$HOME` when relative (use a home-relative path without `~`, or an absolute path); the token value does not belong in fleet.toml. Remote Connect URLs must use HTTPS; plain HTTP is accepted only for loopback. The source uses read endpoints only, caps each request at 10 seconds and each JSON response at 4 MiB, and disables redirects so the bearer token is not forwarded to another host. Transport and response errors are reduced to value-free diagnostics and fall through to the existing CLI source. A named vault is required for the embedded leg; `op_vault`, `FLEET_OP_VAULT`, or a per-call `--vault` selects it. The configured `op_field` / `FLEET_OP_FIELD` selects the field (default `credential`).

Retry semantics: a broker leg that cannot answer is retried before the chain moves on — the budget is sized to real restart windows (a full switch restarts broker + tunnel together; the broker is back in ~16 s) without making a genuinely dead broker a hang: the total budget is **120 s**, the first pause is **2 s** and doubles per attempt up to a **15 s** cap, with a per-attempt ceiling of **10 s** on a single exchange. A cold broker's 503 `secrets not loaded yet` fast-fails immediately instead of spending that budget, so the chain falls through to the fallback at once. The session broker's own dead-upstream frame — 502 `{"error": "broker: …"}`, emitted when no secrets broker is listening behind it at all — fast-fails the same way (#17223); an upstream-generated 502 passed through from a live broker carries no `broker:` prefix and stays retryable. Exactly one broker leg owns the retry budget; when a direct leg exists, the session-broker leg behind it gets no retries. A broker **404 is definitive** about the name and is not retried. If the session-broker socket file does not exist at all, the leg does not burn the retry budget. Resolved values live in a type whose `Debug` is redacted; chain errors count failed sources without ever carrying a value.

Known discrepancy: "the laptop secrets-broker" in the domain summary is **location-relative**. On the sandbox the first leg is a _local_ loopback broker spawned by `fleet init`; on the laptop it is a direct Unix-socket leg; only from the sandbox-through-proxy path is it the laptop's broker.

The three broker service tokens are published in Bitwarden Secrets Manager under the names `fleet.secrets-broker-token`, `fleet.queue-broker-token`, and `fleet.laptop-agent-token`, and live on a seat as mode-0600 files `~/tools/secrets-broker-token`, `~/tools/queue-broker-token`, and `~/tools/laptop-agent-token`. Do not conflate these client-side files with the daemon-side token files in each broker's own config dir (`~/.config/secrets-broker/token`, `~/.config/queue-broker/token`).

## fleet secrets get

```
fleet secrets get [--store <store>] [--vault <vault>] [--upstream | --no-cache] <name>
```

| Flag                  | Argument                   | Default                                        | Meaning                                                                                                                                                                                                                                                                  |
| --------------------- | -------------------------- | ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `<name>` (positional) | secret name                | required                                       | Exactly one name, not starting with `-`. Help flags are answered before arity checks, so `--help` is never mistaken for a secret name.                                                                                                                                   |
| `--store`             | `bitwarden` \| `1password` | `[secrets] store`, else `$FLEET_SECRETS_STORE` | Select the store for this call, over the environment, over fleet.toml.                                                                                                                                                                                                   |
| `--vault`             | project / vault id         | `[secrets] vault`, else `$FLEET_SECRETS_VAULT` | Select the vault or project within the store for this call. A vault with no store, or an unknown store, is a usage error (exit 2).                                                                                                                                       |
| `--upstream`          | —                          | off                                            | Bypass the local broker cache: drop the local direct leg and resolve through the broker network path and the stores (#13948 S5 §5.4).                                                                                                                                    |
| `--no-cache`          | —                          | off                                            | Bypass every broker leg (the Cloudflare door leg included) and resolve straight from the stores. Mutually exclusive with `--upstream`; both together are a usage error (exit 2). Under a 1Password selection either bypass is a no-op — that chain holds no broker legs. |

### Behaviour

Resolves one secret by name through the chain above. The value goes **to stdout and nowhere else**; errors are value-free shapes on stderr. A broken pipe on stdout is a quiet success (the Unix-filter rule), so `fleet secrets get NAME | head` does not fail.

Broker response shapes this verb consumes: a cache hit answers `{"key", "value", "fetched_at_unix", "age_seconds", "source": "cache"}`; a read-through hit answers the same shape with `"source": "bitwarden-read-through"` and `"age_seconds": 0`; a not-loaded broker answers 503 `{"error": "secrets not loaded yet"}`; an absent name answers 404 `{"error": "no such secret"}`; a Bitwarden read-through failure answers a loud 502, never a silent 404-as-if-absent.

### Exit codes

- `0` — ok, value on stdout (including the broken-pipe case).
- `2` — usage (missing/extra name, a name starting with `-`, an unknown flag, `--upstream` with `--no-cache`, or a vault/store selection error).
- `3` — unresolved / broker unavailable and the fallback could not resolve the name either.

### Example

```console
$ fleet secrets get fleet.secrets-broker-token > /dev/null && echo resolved
resolved
```

(The value itself is deliberately not shown; in real use it is piped or captured, never displayed.)

## fleet secrets list

```
fleet secrets list [--store <store>] [--vault <vault>]
```

| Flag      | Argument                   | Default                                        | Meaning                                                                                                              |
| --------- | -------------------------- | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `--store` | `bitwarden` \| `1password` | `[secrets] store`, else `$FLEET_SECRETS_STORE` | Select the store for this call.                                                                                      |
| `--vault` | project / vault id         | `[secrets] vault`, else `$FLEET_SECRETS_VAULT` | Select the vault or project within the store. A vault with no store, or an unknown store, is a usage error (exit 2). |

### Behaviour

Lists the names in the broker's cache, one per line — names only, never values. Source selection mirrors `get`'s first leg only: the direct broker source when the broker's own socket is configured/live, else the session-broker source over the session broker socket plus the configured secrets token file.

Known discrepancy: `list` has **no `bws` fallback**, contradicting the symmetry the domain summary ("broker first, Bitwarden as fallback") suggests. A broker failure is loud — stderr plus exit 3 — because a `bws` listing has different semantics: it enumerates the vault, not the broker's cache, so it is never silently substituted.

### Exit codes

- `0` — ok, names on stdout.
- `2` — usage (a trailing argument, an unknown flag, `--upstream` or `--no-cache` — the cache controls are a `get` surface and are never silently ignored here — or a vault/store selection error).
- `3` — broker unavailable. There is no fallback for this verb.

### Example

```console
$ fleet secrets list
fleet.laptop-agent-token
fleet.queue-broker-token
fleet.secrets-broker-token
```

Names only; the listing is the broker's cache, not the vault.

## fleet secrets refresh

```
fleet secrets refresh
```

| Flag | Argument | Default | Meaning                          |
| ---- | -------- | ------- | -------------------------------- |
| —    | —        | —       | Takes no arguments and no flags. |

### Behaviour

Forces the local secrets broker to refresh now — through its peer leg
first, then the upstream store legs (#13948 S5 §5.4) — instead of
waiting for the next tick: it posts the broker's `/refresh` (202),
then polls the broker's health until the refresh settles (120 s bound,
500 ms interval) and reports the settled result:

```console
$ fleet secrets refresh
refresh complete: leg=peer secrets=244 last_refresh_unix=1764123456
```

The leg is `peer`, `upstream-delta` or `upstream-full` — the leg that
served the broker's last successful refresh, which the broker also
publishes on its `/health` and `/peer/status` (null before the first
success). A broker predating the leg field reports `unknown`. Output
carries counts only, never secret names or values. Any argument past
a help flag is a usage error, so a mistyped secret name can never be
mistaken for a refresh.

### Exit codes

- `0` — ok, the refresh settled and the report above was printed.
- `2` — usage (any argument or flag).
- `3` — the broker is unreachable, the refresh failed, the broker is
  not serving, or it did not settle within the wait bound.

## fleet secrets set

Store a secret in one store. The value is read from stdin (a single
trailing newline is stripped) and never taken from argv, printed, or
logged. The name is mapped through the configured prefix exactly as
`get` maps it, so a scoped `set` is read back by a scoped `get`.

`--store` is `bitwarden` (the default; `--vault` names the project,
overriding `[secrets] bws_project_id` / `$FLEET_BWS_PROJECT_ID`) or
`1password` (`--vault` names the vault, overriding `[secrets]
op_vault` / `$FLEET_OP_VAULT`). The `$FLEET_SECRETS_STORE` and
`$FLEET_SECRETS_VAULT` variables are the flag fallbacks. Both stores
verify the write by reading the name back before reporting success.

### Scope prefix and 1Password field

- **Prefix scope (`$FLEET_SECRETS_PREFIX` / `[secrets] prefix`):**
  `$FLEET_SECRETS_PREFIX` overrides `[secrets] prefix` in `fleet.toml`
  (empty or blank values count as unset). When set, secret names are
  mapped under `<prefix>.<name>` using `.` as the separator; dotted
  prefixes such as `team.42` are valid, and trailing `.` is rejected.
- **1Password item field (`$FLEET_OP_FIELD` / `[secrets] op_field`):**
  `$FLEET_OP_FIELD` overrides `[secrets] op_field` in `fleet.toml` and
  defaults to `credential` (`OpSource::DEFAULT_FIELD`). A value that is
  not a single valid secret-reference path segment disables the
  1Password source rather than reading an unintended field.

### Exit codes

- `0` — stored and verified.
- `2` — usage (no name, a second positional, an unknown flag or store).
- `3` — the name was refused, the store is not configured, or the
  write or its read-back verification failed.

## fleet secrets put

The dual-write put (#13948 S5): one call writes **both** stores —
the Bitwarden project is the primary (its write is the commit
point) and the 1Password vault is the mirror. The value is read
from stdin under the same rules as `set`, and the name is mapped
through the configured prefix.

Each side is stamped at write time with the sync metadata
(`fleet-sync/1 counterpart=<other-store>:<name> kind=secret
hash=<anchor>`, the anchor being a truncated SHA-256 of the value),
so the periodic reconcile can prove both sides hold the same write
from the stamps alone and repair drift from the primary.

Partial failures are reported by store name, never claimed as
both-sided:

- Primary failure: nothing lands; exit 3.
- Mirror failure after the primary landed: exit 3, the report names
  the failed store, and a name-only pending record
  (`fleet-sync.pending.<name>`, carrying the stamp — names and the
  hash anchor, never the value) is left in the primary for the
  reconcile to close.
- Either store unconfigured on the seat: exit 3 naming it. `put`
  never falls back to a silent single-store write.

### Exit codes

- `0` — both stores landed and verified.
- `2` — usage (no name, a second positional, any flag).
- `3` — the name was refused, a store is not configured, the
  primary failed, or the outcome is one-sided.
