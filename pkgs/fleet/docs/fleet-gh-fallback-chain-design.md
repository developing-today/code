# `fleet gh` fallback chain — design (code#16826)

> Implementation status (2026-11-29): implemented in the PR that
> landed this document. Where the real source disagreed with the
> patch plan's assumptions, the implementation adapted and the
> deviation is recorded on code#16826: the crate is synchronous
> (std threads + ureq + Condvar, no tokio/reqwest), so the bounds
> are expressed as TcpStream read timeouts, a ureq agent timeout,
> and a Condvar `wait_timeout`; the daemon had no failure cache
> to align, so one was added at the design's 30s; the secrets
> broker already bounds its attempts (10s, fleet-secrets
> `BROKER_ATTEMPT_TIMEOUT`) and keeps that bound per design §5's
> allowance. Tier 3 is consumed once per invocation (later
> rotation candidates skip it rather than re-run `gh` under the
> identical token) and fleet-App candidates pass `?owner=` to
> select their installation. The agent last-resort runbook
> landed beside this file as `runbook-agent-last-resort.md`.

# `fleet gh` fallback chain — design

- Ordered by: Drew, 2026-11-29 ("gh-daemon resilience programme (2026-11-29)")
- Target: `developing-today/code`, `pkgs/fleet` (the `fleet gh` module), fleet 0.1.0 baseline
- Status: design complete; implementation blocked on source access (see `patch-plan.md`
  in this folder for the blocker evidence and the mechanical change plan)
- Scope guardrails: no changes to `.opencode/opencode.jsonc`; secrets referenced by
  name only, never by value; GitHub writes only via `fleet gh` when it answers
  within a bounded timeout.

## 1. What exists today (verified on this seat, 2026-11-29)

`fleet gh` runs the real `gh` CLI under a rotating fleet token: the
developing.today GitHub App's installation tokens first, personal tokens last;
a rate-limit or permission failure fails over to the next token, and the caller
sees only the final attempt's output and exit code.

Token resolution goes through credential-cache daemons (code#10742):

- Default chain: `127.0.0.1:4802` (local sandbox daemon), then
  `100.99.113.103:4802` (laptop daemon).
- `--cache-addr <addr>...` (repeatable) overrides every daemon address for one
  call; `--no-cache` bypasses the daemons and resolves in-process;
  `FLEET_GH_CACHE` is a comma list (a bare address gets port 4802);
  daemon bind via `FLEET_GH_CACHE_BIND` / `cache-serve --bind`.
- Addresses also come from the host config, `fleet.toml` section `[gh]`,
  fields `cache_local` / `cache_laptop` on the `GhConfig` struct (confirmed in
  the shipped binary). On this seat `~/.config/fleet/fleet.toml` has no `[gh]`
  section, so the compiled-in defaults are in force.
- `fleet gh cache-serve` runs a daemon: secret resolutions, App JWTs,
  installation tokens and per-App installation lists, memory-only,
  single-flight minting, entries carry a TTL, failures are cached <60s.
- `fleet gh cache-status` probes the daemons and prints counts only (entry
  counts by kind, hit/miss counters, soonest expiry; no key names or values);
  it exits 3 when no daemon answered.
- When no daemon answers, the client resolves in-process and says so on
  stderr — never silently. That fallthrough exists today; what it lacks is a
  bound (see §2).

## 2. The failure this fixes (2026-11-29, ~14:06Z onward; re-verified 14:47–14:52Z)

Sandbox egress died: the proxy accepts TCP and never responds, and tailnet
connects are refused by policy. Reproduction evidence gathered for this design
(full log in `patch-plan.md` §0):

- `curl -sS -m 12 https://api.github.com/` → connection timed out after
  12001 ms, `http=000`, curl exit 28.
- `timeout 20 fleet gh api rate_limit` → no output at all in 20s.
- `timeout 5 fleet gh --no-cache api user` → no output in 5s: the in-process
  fallthrough hangs the same way.
- `fleet gh cache-status` → local daemon `UP` but empty and accumulating
  misses (`entries=0 kinds:[] hits=0 misses=29`, five minutes later
  `misses=34`); laptop daemon `DOWN … connect failed: Operation not
permitted (os error 1)`.

Root defects, as diagnosed in the order:

1. No bounded timeout on the daemon's upstream mint (api.github.com).
2. Single-flight wait unbounded — one stuck mint blocks every request queued
   behind it, so the local daemon is "UP" and useless.
3. Client-side per-tier failover is so slow it is indistinguishable from a
   hang.
4. Only two cache tiers exist, and both ride the same failure-prone local
   fabric (sandbox egress / tailnet). When the fabric dies, every path dies.

## 3. Drew's chain (the requirement, verbatim order)

Failover is **immediate and automatic** — no sleeps, no retry loops inside a
call; the moment a tier fails, the walk moves to the next tier.

| Tier | Source                                              | Transport                                                                   |
| ---- | --------------------------------------------------- | --------------------------------------------------------------------------- |
| 1    | Local sandbox cache daemon                          | TCP, as today                                                               |
| 2    | Laptop cache daemon                                 | TCP (tailnet), as today                                                     |
| 3    | Cloudflare token endpoint — Worker `fleet-gh-cache` | HTTPS `GET /token`, bearer auth                                             |
| 4    | Direct: existing in-process token resolution        | App mint in-process, then personal tokens from the secrets broker (by name) |

Plus daemon-side: `cache-serve` must bound its mint (upstream HTTP timeout)
and bound how long a request waits on an in-flight mint before returning the
cached-failure path.

Tier 3 contract (fixed by the sibling Worker lane; the client is built to
exactly this): HTTPS GET, header `Authorization: Bearer <bearer>`, success is
HTTP 200 with JSON body `{"token": "…", "expires_at": "<RFC 3339>"}`. The URL
is configurable (§5); no Worker URL is baked into the binary.

Semantics of tier 3, deliberately narrower than tiers 1–2: the daemons are
full caches (secrets, JWTs, installation lists, installation tokens). The
Worker returns **one installation token**. A tier-3 hit therefore satisfies
the current rotation candidate directly: the client takes the token, records
its `expires_at`, and proceeds to run `gh`. If that `gh` run then fails over
(rate limit / permission — the existing rotation rule), the next candidate's
resolution re-walks the chain, with the dead-tier memo (§6) making the re-walk
cheap. Tier 3 is a token source, not a cache replica; do not grow it into one.

## 4. The chain as a state machine

One **walk** produces one rotation candidate (one token) for one `fleet gh`
invocation's current attempt. Per invocation, the walk runs at most once per
rotation candidate, and dead tiers are memoised across candidates (§6).

```
                 ┌────────────┐
   start ───────►│  T1 LOCAL  │── HIT ──────────────────────┐
                 └─────┬──────┘                             │
                  FAIL │ (any of: connect, timeout,         │
                       │  protocol error, HTTP error,       ▼
                 ┌─────▼──────┐                        ┌─────────┐
                 │ T2 LAPTOP  │── HIT ────────────────►│  TOKEN  │──► run gh;
                 └─────┬──────┘                        └─────────┘    existing
                  FAIL │                                                  rotation
                       ▼                                                  failover may
                 ┌────────────┐                                           re-walk
                 │ T3 CF HTTPS│── HIT ──────────────────────▲
                 └─────┬──────┘
                  FAIL │ (incl. not configured → skip instantly)
                       ▼
                 ┌────────────┐   success    ┌─────────┐
                 │ T4 DIRECT  │─────────────►│  TOKEN  │
                 │ (in-proc.) │              └─────────┘
                 └─────┬──────┘
                  FAIL ▼
                 ┌────────────┐
                 │ ALL-DOWN   │  hard error, exit non-zero, stderr names
                 └────────────┘  every tier tried and its failure class
```

Per-tier attempt states: `TRYING → HIT | FAIL(class)` where `class ∈
{connect, timeout, http-status, bad-body, expired-token, not-configured}`.
Rules:

- **HIT (TCP tiers):** daemon answered with a usable entry/token, as today.
- **HIT (tier 3):** HTTP 200, body parses, and `expires_at` is at least 30s in
  the future (clock-skew / about-to-die guard). A token expiring sooner is
  `FAIL(expired-token)` — handing `gh` a dead token wastes the one thing this
  design buys: time.
- **FAIL → next tier, immediately.** No backoff inside a walk. Slowness is
  controlled by the per-tier timeout budget (§5), not by waiting.
- **`--no-cache`** skips T1–T3 and starts at T4 (unchanged meaning: "resolves
  in-process"), except that T4 is now bounded (§5) instead of hanging.
- **ALL-DOWN is loud:** the error lists each tier and its failure class, in
  the spirit of today's "resolves in-process and says so on stderr — never
  silently". A silent fallthrough at any step is a bug.
- Every transition is counted (per tier: attempts, hits, fails by class,
  last-failure timestamp) for `cache-status` (§7) and for the client-side
  negative cache (§6).

## 5. Timeout budget

Adopted from Drew's suggestion, with one deliberate tension kept and
explained: the client gives up on a daemon (5s) **before** the daemon gives
up on a mint (single-flight wait 10s, upstream 15s). That is correct, not a
mistake — the client should never wait for a mint; the daemon keeps minting
in the background and caches the result, so the _next_ call hits. A client
that waits for mints re-creates today's convoy behind a stuck upstream.

| Budget             | Value                  | Applies to                                | Justification                                                                                                                                                                                                                                 |
| ------------------ | ---------------------- | ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| TCP connect        | **2s**                 | T1, T2 connect                            | Healthy LAN/tailnet connects complete in <100 ms; 2s is ≥20× headroom. Anything longer only delays failover — the exact defect being fixed. Policy-refused connects (today's laptop `EPERM`) fail instantly anyway.                           |
| Daemon request     | **5s**                 | T1, T2 whole request                      | A healthy daemon answers from cache in milliseconds. The only slow path is waiting on a mint, which the client must not do (above). 5s covers a loaded daemon and a slow LAN with room to spare.                                              |
| CF request         | **8s**                 | T3 whole request (connect+TLS+response)   | Public HTTPS through an egress proxy, plus a possible cold Worker mint upstream of the response. 8s covers TLS + Worker + GitHub round trips with headroom, and is still short enough that T1+T2+T3 worst case stays ≈18s.                    |
| Mint upstream      | **15s**                | Daemon-side mint; T4 in-process mint      | Total HTTP-client timeout for api.github.com calls (connect phase capped at 5s inside it). GitHub answers in <2s when reachable; 15s is generous for a sick-but-alive path and hard-bounds a dead one.                                        |
| Single-flight wait | **10s**                | Daemon-side, per waiter                   | A waiter whose mint hasn't landed in 10s gets the cached-failure response (§6) instead of blocking. The mint itself continues detached under its own 15s budget and populates the cache. One stuck mint can never again convoy every request. |
| Broker resolution  | **5s**                 | Daemon-side and T4 secret lookups by name | Same class of local IPC as the daemon request; an unbounded broker call is the same bug wearing a different hat. (Included for completeness; if the existing broker client already bounds its calls, keep its bound and note it in the PR.)   |
| Status probe       | **2s** TCP / **3s** CF | `cache-status` per endpoint               | Status must stay fast and counts-only, as today. CF gets +1s for TLS.                                                                                                                                                                         |
| Skew guard         | **30s**                | T3 `expires_at`, cached entries           | Tokens expiring within 30s are treated as absent.                                                                                                                                                                                             |

Worst-case walk, everything dead: T1 5s + T2 5s (connect failures usually
make these much faster) + T3 8s + T4 one bounded mint attempt per rotation
source at 15s. That is a slow **failure**, not a hang — bounded, reported per
tier, and shrunk on subsequent calls by the negative cache (§6). The healthy
paths are unchanged in cost: T1 hit ≈ milliseconds.

No new global-deadline knob: per-tier budgets plus the negative cache are
sufficient, and a global cap that can truncate a healthy T4 mint would trade
a clear model for a surprising one.

## 6. Failure caching

Three layers, each with a distinct job; none caches a _value_, only failures
(keys and token values never enter any failure record):

1. **Daemon-side (existing, kept):** mint/resolution failures are cached
   <60s. Align the constant to **30s** so daemon and client layers expire
   together and recovery is noticed within half a minute. The single-flight
   change: when a waiter's 10s wait expires, the daemon returns this same
   cached-failure response shape — waiters and later callers see one
   consistent "failed, retry after TTL" answer.
2. **Client in-walk memo (new, per invocation):** a tier that FAILs is not
   tried again for later rotation candidates within the same `fleet gh`
   invocation. Without this, a 4-candidate rotation against a dead fabric
   pays the full walk four times.
3. **Client cross-invocation negative cache (new):** `fleet gh` is a
   one-shot CLI, so an in-memory cache alone cannot stop every cron lane and
   shell on the seat re-probing a dead laptop tier every few seconds. Keep a
   small stamp file — `~/.cache/fleet/gh-tier-failures.json` (XDG cache dir)
   — recording per tier: failure class + timestamp. TTL **30s** for
   `timeout` / `http-status` / `bad-body`, **60s** for `connect` (a refused
   or unreachable address rarely heals in under a minute; today's `EPERM`
   case). A tier inside its TTL is skipped instantly and the skip is named
   on stderr at debug verbosity only — the ALL-DOWN error still lists it,
   marked `negative-cached`. The file holds tier ids, classes and timestamps
   only — no addresses beyond the tier's configured identity, no tokens, no
   key names. A successful HIT deletes the tier's entry. Corrupt or
   unreadable stamp file = empty cache, never an error.

## 7. `cache-status` extension

One line per tier, in chain order, same counts-only discipline (no token
values, no key names, no bearer):

```
127.0.0.1:4802        UP    entries=12 kinds:[install-token] hits=40 misses=3 min_ttl=812s uptime=3600s
100.99.113.103:4802   DOWN  cache daemon …: connect failed: Operation not permitted (os error 1)
https://<cf-host>     UP    http=200 token_ttl=3540s latency=212ms
https://<cf-host>     DOWN  http=503 latency=180ms        (or: timeout after 3s)
```

- TCP lines: unchanged format (the first two lines above are today's real
  output shape).
- CF line: probe is `GET /token` with the configured bearer — the contract
  guarantees only `/token`, so there is no separate health endpoint to
  depend on. The returned token is **discarded**, never printed; the line
  reports HTTP status, latency, and `token_ttl` derived from `expires_at`.
  If the Worker later grows a `GET /health`, prefer it; do not block on it.
- If tier 3 is not configured, print `https://-  NOT-CONFIGURED` (or omit the
  line and say so in the summary — pick one in the PR and test it; this
  design's preference: print the line, so an operator can see the tier
  exists but is unset).
- **Exit code:** 3 only when _no_ tier answered — now including tier 3. A CF
  UP with both daemons DOWN exits 0. Tier 4 is in-process and is not probed.

`fleet gh tiers` (rotation-source headroom) is a different command and is
unchanged.

## 8. Configuration surface

Precedence, highest first, per tier list as a whole (no mixing of sources —
the first source that yields a list wins, exactly as `--cache-addr` /
`FLEET_GH_CACHE` / config already behave for TCP):

1. `--cache-addr <entry>...` — repeatable, one-call override, as today.
2. `FLEET_GH_CACHE` — comma list, as today.
3. `fleet.toml` `[gh]` — `cache_local`, `cache_laptop`, **new `cache_cf_url`**.
4. Compiled defaults — local `127.0.0.1:4802`, laptop `100.99.113.103:4802`,
   CF **unset** (tier 3 skipped until configured; no guessed Worker URL is
   ever baked in).

**New entry kind in the same lists:** an entry beginning `https://` is a CF
tier; any other entry is a TCP daemon address (bare address gets port 4802,
as today). Position in the list is chain position, so an operator can reorder
tiers without new flags. `http://` (plaintext) entries are a hard parse
error: a bearer-authenticated token endpoint is never spoken to in clear.

**New config keys** (on the existing `GhConfig` struct, beside
`cache_local` / `cache_laptop`):

```toml
[gh]
cache_local    = "127.0.0.1:4802"        # existing
cache_laptop   = "100.99.113.103:4802"   # existing
cache_cf_url   = "https://fleet-gh-cache.<account-subdomain>.workers.dev"
cache_cf_token_name = "fleet-gh-cache.bearer"   # secrets-broker NAME only
```

- `cache_cf_url`: base URL of the Worker; the client requests
  `<cache_cf_url>/token`. Trailing slash tolerated. (If the deployed Worker
  serves the token at its root instead, the sibling lane's contract —
  `GET /token` — governs; the client follows the contract, not this example.)
- `cache_cf_token_name`: the **name** under which the bearer is held in the
  secrets broker, resolved at call time through the same by-name route tier 4
  uses for personal tokens. The bearer value never appears in `fleet.toml`,
  in env, in logs, or in `cache-status` output. The exact name is set when
  the Worker lane lands its secret; the key ships unset.
- Env equivalents for one-call overrides: `FLEET_GH_CACHE_CF_URL`,
  `FLEET_GH_CACHE_CF_TOKEN_NAME` — following the existing `FLEET_GH_CACHE*`
  naming family. An `https://` entry supplied via `--cache-addr` /
  `FLEET_GH_CACHE` needs its bearer too: it uses `cache_cf_token_name` /
  `FLEET_GH_CACHE_CF_TOKEN_NAME` (there is one CF bearer per seat, not one
  per entry; multiple distinct CF endpoints with distinct bearers are out of
  scope).

Backwards compatibility: with `cache_cf_url` unset, behaviour is today's
chain plus bounded timeouts and failure caching — strictly better, no config
migration, no flag day.

## 9. Daemon-side changes (`cache-serve`)

1. **Bounded mint:** the HTTP client used for api.github.com mint calls gets
   a 15s total timeout (5s connect). Applies to installation-token mints and
   the `/app/installations` list fetch alike.
2. **Bounded single-flight wait:** waiting on an in-flight mint is capped at
   10s. On expiry the waiter receives the cached-failure response (the mint
   failure is recorded in the failure cache with the 30s TTL). The mint
   itself is **detached** from the waiter: it runs to its own 15s bound and,
   on success, populates the cache — so a timed-out waiter costs nothing and
   the next caller hits.
3. Nothing else changes: memory-only, cold on restart, counts-only status,
   no disk writes.

## 10. Test plan

Unit tests (in-crate, beside the gh module; names are the implementer's to
match house style):

- **Walk order:** fake tiers scripted as [fail, fail, hit] return the third
  tier's token and record attempts in exactly T1→T2→T3 order; [hit, …]
  never touches T2/T3.
- **Entry parsing:** bare host gets port 4802; `host:port` kept; `https://…`
  parses as CF tier; `http://…` is a parse error; list order preserved
  across mixed kinds.
- **Config precedence:** `--cache-addr` beats `FLEET_GH_CACHE` beats
  `fleet.toml` beats defaults; `cache_cf_url` unset ⇒ tier 3 skipped
  instantly (`not-configured`, zero elapsed).
- **Timeout enforcement:** a fake daemon that accepts and never responds
  fails the tier in ≤5s (+ scheduling slack) and the walk proceeds; a fake
  CF endpoint that hangs fails in ≤8s.
- **CF client:** against a local HTTPS test server — correct `Authorization`
  header (value asserted server-side, never logged), `{token, expires_at}`
  parsed, `expires_at` inside the 30s skew guard ⇒ `FAIL(expired-token)`,
  non-200 ⇒ `FAIL(http-status)`, malformed JSON ⇒ `FAIL(bad-body)`.
- **Daemon single-flight:** fake upstream mint that hangs ⇒ waiter gets the
  cached-failure response in ≤10s; upstream later succeeds ⇒ next request
  hits the populated cache; upstream that hangs past 15s ⇒ mint aborted,
  failure cached 30s.
- **Negative cache:** failed tier skipped within TTL and retried after;
  `connect` class gets 60s, others 30s; HIT clears the entry; corrupt stamp
  file treated as empty.
- **cache-status:** CF UP/DOWN/NOT-CONFIGURED lines render counts-only;
  exit 0 when only CF answers; exit 3 when nothing answers.

End-to-end (fleet Actions exec session or CI — never the laptop nix store):

1. Build `fleet` from the branch; put it first on PATH in the exec session.
2. Start a local `cache-serve`; `fleet gh api rate_limit` answers via T1.
3. **Stop the local daemon** → the same call still answers, via the next
   configured tier (stand up a second daemon as "laptop", or a stub HTTPS
   server implementing the `/token` contract as tier 3), and stderr names
   the tier that served.
4. Blackhole the mint upstream (point the daemon at an unroutable GitHub
   address / firewall the exec session) → a token request returns the
   cached-failure path in ≤10s, and `fleet gh` falls through to its next
   tier instead of hanging — the 2026-11-29 reproduction, inverted.
5. Regression: `--no-cache`, `--raw`, `tiers`, `closures` behave as before.

Acceptance for the PR: all unit tests pass in CI/Actions exec; e2e steps
2–4 demonstrated in the exec session with timings recorded on the PR;
`cache-status` output for the all-dead case matches §7.

## 11. Out of scope / non-goals

- Building or deploying the Worker itself (sibling lane); this design only
  consumes its contract.
- Changing the token rotation order, the App set, or personal-token fallback
  inside tier 4.
- Any change to `.opencode/opencode.jsonc`.
- Persisting tokens anywhere new. The only new on-disk state is the
  failure-class stamp file (§6.3), which contains no secrets.
