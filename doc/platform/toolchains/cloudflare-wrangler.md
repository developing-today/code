# Cloudflare — the `cf` toolchain

**Standing rule (Drew's ruling, 2026-12-28): wrangler is not used for anything — only `cf`.**
This doc replaces the older "cf first, wrangler configured as fallback" setup cycle; that
fallback rule is retired. The census of record, the verified cf equivalent map, and the
conversion order live in
[#35124](https://github.com/developing-today/code/issues/35124). The file keeps its
historical name and path because the toolchain index and other docs link here; the tool it
documents is `cf`.

`cf` is the Cloudflare CLI. It deploys Workers from project config, and it resolves the
account from the API token — no account-id flag is needed (proven live, #35124).

## Download / Install

Verified installs (#35124):

- **Seat:** `cf` 1.0.0-beta.20 at `~/tools/bin/cf`. The npm package is installed with
  `--prefix` under persistent disk, because npm's default `/usr` prefix is on the wiped
  overlay: `~/tools/cf/` — package.json pins `cf: ^1.0.0-beta.20`; binary symlinked
  `~/tools/bin/cf -> ~/tools/cf/node_modules/.bin/cf`. Reinstall after loss:
  `npm --prefix ~/tools/cf install`, then confirm the symlink in `~/tools/bin/`.
- **Laptop:** `cf` 1.0.0-rc.6 from the laptop profile.
- **Per-project:** the npm package `cf` as a project dependency in converted projects
  (developing-today/nix-cache pins 1.0.0-rc.2).

Account: "Developing.today.llc.domains.0@gmail.com's Account" (account id truncated as
`234b866b…` in notes). Do not pass the account id around: `cf` resolves it from the token.

## Gather secrets

- Auth is the `CLOUDFLARE_API_TOKEN` environment variable, fetched from the Secrets Door
  at invocation time — never stored in files, project config, or chat. Token names are
  unchanged by the wrangler ban:
  - `cloudflare.api-token-day-to-day` — **the routine token**: Workers Scripts/KV/R2/D1/Queues read+write + Workers Tail read, scoped to this account only (minted 2026-10-07).
  - `cloudflare.api-token-ai-inference` — AI Gateway Read+Run + Workers AI Read+Write, account-scoped. Also the token the opencode service fetches fresh each boot (see index/services notes).
  - `cloudflare.api-token-account-wide` — broad admin copy. **NEVER put this in Worker secrets or env files** — mint scoped tokens from it instead.
  - R2 S3 credentials: `cloudflare.r2-worker-*` (dedicated bucket-scoped pair the nix-cache worker uses) vs `cloudflare.r2-*` (broad pasted admin copy, kept, not used by the worker). R2 S3 rule learned 2026-10-07: S3 Access Key ID = token id, Secret Access Key = SHA-256(token value).
- The old stdin token-bridge helpers (`pkgs/cf/wrangler-authed.py`,
  `pkgs/cf/wrangler-secret.py`, and the seat copies under `~/tools/cloudflare/`) are
  wrangler-era tooling: they convert with their callers as census cluster C, and no new
  procedure may be written against them. Plain `cf` invocations take the token from the
  environment directly.

## Configure

- No persistent auth file is kept; auth is per-invocation via the env var above.
- `cf deploy` builds from project config. Converted projects carry a
  `cloudflare.config.ts`; a `wrangler.toml` can remain as a checked config source during
  a Worker's transition (nix-cache proves this via its `scripts/cf_deploy.py`). Config
  files are not themselves ban violations — they convert per-Worker with its deploy path
  (census cluster D).
- R2 must be enabled in the Cloudflare Dashboard before any R2 API works — before Drew enabled it (2026-10-05) the API returned error 10042 "Please enable R2 through the Cloudflare Dashboard". After enabling, Workers/KV/D1/Queues APIs all returned 200 with no further dashboard activation.

## The cf equivalent map

Verified against the CLIs' own help and live probes (#35124):

| wrangler (retired) | cf |
|---|---|
| `r2 object put/get/list` | `cf r2 objects put/get/list --bucket-name` |
| `whoami` | `cf auth whoami` |
| `deploy` | `cf deploy` |
| `versions upload` | `cf workers versions create` (`--tag` / `--message` / `--secrets-file`) |
| `versions view` | `cf workers versions get` |
| `versions deploy X@100` | `cf workers deployments create` |
| `deployments status/list` | `cf workers deployments list` / `get` |
| `secret put` | `cf workers secrets update <name> --text` |
| `triggers deploy` | `cf workers triggers deploy` |
| `d1 execute` | `cf d1 query` / `cf d1 raw` |
| `d1 create` / `d1 migrations apply` | `cf d1 create --name` / `cf d1 migrations` |
| `kv namespace create` | `cf kv namespaces create --title` |
| `r2 bucket create` | `cf r2 buckets create --name` / `create-by-name` |
| `queues create` | `cf queues create --queue-name` |
| `pages deploy` | `cf pages deploy` |
| `dev` | `cf dev` |
| `delete` | `cf workers delete` |
| `login` | `cf auth login` |
| `d1 export` | **no equivalent — see Known gaps** |

Notes on the shape differences that bite:

- `cf r2 objects` is remote by default and has **no local-store mode** — the #35119 trap
  class (a put silently landing in a local store instead of R2) does not exist under cf.
  The id-nav publisher was the first conversion (PR #35122): `publish-snapshot.sh`
  uploads via `cf r2 objects put`, proven end to end against the live Worker.
- `cf workers deployments create` has a different argument/output shape from
  `versions deploy`, and there is no 1:1 `deployments status` command — current-deployment
  logic is derived from `cf workers deployments list`/`get`. Driver logic built on
  wrangler's JSON must be re-derived, not renamed (this is census cluster A).

## The versions / deployments release pattern

The staged release pattern under cf, as proven by the converted projects:

1. Upload a new version without promoting it:
   `cf workers versions create --tag <tag> --message <message>` (add `--secrets-file`
   when the version carries secret bindings).
2. Read it back: `cf workers versions get`.
3. Health-check the staged version by its versioned route.
4. Promote by creating a deployment at 100% for that version:
   `cf workers deployments create`.
5. Confirm the live deployment from `cf workers deployments list` / `get` — there is no
   `status` shortcut; the current deployment is the one the list reports as active.
6. Rollback is a new deployment naming the previous version id — no re-upload needed.

## Test

```bash
cf --version        # seat: 1.0.0-beta.20; laptop profile: 1.0.0-rc.6
# Auth check (token fed transiently via CLOUDFLARE_API_TOKEN, never echoed):
#   cf auth whoami → expected: the account above listed, resolved from the token
```

Known cosmetic failures that are NOT auth failures: `/user/tokens/verify` returns 401 "Invalid API Token" for this token type while resource calls succeed; `/user` returns 403 (needs user-level auth; expected for API tokens).

## Known gaps in cf

- **No `d1 export`.** `cf d1` has create/delete/edit/get/list/migrations/query/raw/
  time-travel/undelete/update — no export. `pkgs/cold-store-reaper/scripts/export-d1-gateway.sh`
  therefore stays on wrangler as a **recorded exception** (census cluster G) until cf
  grows an export or the export is re-implemented on the Cloudflare API. It is the only
  sanctioned wrangler invocation; do not copy its pattern anywhere else.
- **`cf d1 query --sql` rejects full-line `--` comments.** There is also no `--file`
  input. Workaround, as shipped in nix-cache PR #36: strip full-line `--` comment lines
  from the SQL before passing it via `--sql`.
- **Secrets are text-only via argv.** `cf workers secrets update <name> --text` takes
  the value as an argument — there is no stdin mode, so the wrangler-era stdin secret
  pattern has no exact cf twin, and the value must be passed with no trailing newline
  (a stray `\n` breaks `timingSafeEqual` checks and SigV4 signatures). Callers that
  relied on piping a secret on stdin convert with this in mind (census cluster C).

## What is being retired, and in what order

Per #35124: the cf-worker release system converts first (cluster A), then the standalone
deploy scripts and the token-bridge helpers together (B + C), living docs convert with
the item they describe (E), Worker config files convert per-Worker with their deploy
path (D), and the wrangler supply — `pkgs/wrangler/`, the laptop profile entry, and the
seat's `~/tools/wrangler` install — retires **last** (cluster F), after the live paths
that still use it have converted. Until its cluster lands, a surviving wrangler mention
in a doc that describes a still-wrangler path is a conversion pending, not permission
to write new wrangler procedures.

## Known quirks & what has NOT worked

- **Cloudflare edge error 1010 blocks non-browser User-Agents:** python-urllib's default UA gets 403 on workers.dev even for no-auth routes, and on models/AI-Gateway hosts. Use a browser UA header for worker/API test requests. This once masqueraded as a "wrong upload secret" for an hour. Bun's fetch passes where urllib fails.
- The exec `stdin` parameter + heredoc conflict silently emptied the token in three consecutive auth checks (reported "not authenticated" when the token was fine). Use `python3 -c '...'` (no single quotes inside) and let `stdin` carry the secret.
- Python `http.client` ignores proxy env vars and fails direct TLS (SSL WRONG_VERSION_NUMBER) — use `urllib.request`, which honours them.
- Hand-rolled SigV4 DELETE against R2 kept failing (2026-10-07 probe-object cleanup) — use a real S3 client for R2 object cleanup if it matters.
- Presign flow for the nix-cache worker is verified end-to-end: presign 200 → signed R2 URL → PUT 200 (bypasses the 100 MB Worker request-body limit; Worker never touches the bytes).
