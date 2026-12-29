# fleet search

`fleet search` is the atlas-search client surface over the live Atlas service contract: **hybrid FTS+vector search over the Atlas corpus**, with classification filters. Search "joins unchanged" after the service cutover; the service role itself is `fleet serve search` (see [fleet serve](serve.md)). Four registered subcommands: `search` (the default), `get-chunk`, `serve` (routed to `fleet serve search` under the `search-serve` capability, supporting the `atlas-search serve` argv0 spelling), and `backup` (the atlas-backup routine, #14129 — not part of the atlas-search client surface). `init` and `fetch-model` are usage errors naming the standalone artifact — they stay on the standalone atlas-search artifact.

See also [Search: the Atlas corpus](../concepts/search.md).

Invocation shapes:

```
fleet search <query> [options]
fleet search search <query> [options]   (atlas-search's own shape — the leading `search` token is stripped)
fleet search get-chunk <chunk-id> [options]
fleet search serve [options]            (routed to `fleet serve search`; requires `search-serve`)
```

## Routing (both verbs)

- **Via-service route:** an in-process client speaking the Atlas service's **loopback HTTP job protocol** to the service at `--service-url` (default `http://127.0.0.1:18760`): submit a search job, wait for it (unless `--no-wait`, which prints the job handle), render the result so output matches atlas-search in shape. The backend behind the service is a read-only Turso corpus store with one shared Snowflake embedder.
- **Standalone route:** there is no second embedder/backend in the fleet workspace — the client **delegates to the kept standalone `atlas-search` binary on PATH**, passing the caller's arguments in atlas-search's own shape (with `--via-service`/`--standalone` stripped, and `ATLAS_SEARCH_VIA` removed from the child's environment so an ambient value can't silently re-route it), inheriting its stdout byte-for-byte. A missing artifact is exit 3 with a message naming it as "the search domain's kept standalone".
- **Precedence:** explicit `--via-service` / `--standalone` first; then env `ATLAS_SEARCH_VIA=service|standalone`; then fleet.toml `[search] via`; then the seat default:
  - **Sandbox seat → via-service**, with a **loud** standalone fallback (stderr: "fleet search: warning: --via-service: {detail}; falling back to standalone"). The via-service client reaches the laptop's loopback service through the loopback forward on the shared laptop-ssh control connection.
  - **Laptop seat → standalone.** The seat signal is the _service's own config file_ `~/.local/state/atlas-search/service.json`: only the serving host has one.
- **Provisioning / sensitivity ceilings:** the via-service client presents a per-seat bearer token — env `ATLAS_SEARCH_TOKEN`, else the JSON file at **`~/.config/atlas-search/client.json`** (a JSON object with one token string field, file mode 0600). Identities are named in the service config; the **server** clamps `--max-sensitivity` to the identity's ceiling: identity `drew-cli` → `sensitive`, identity `sandbox-scripts` → `internal`. The fleet verb adds no ceiling logic of its own. A seat with no client.json cannot use the service route and falls back to standalone.

## fleet search search

```
fleet search <query> [options]
fleet search search <query> [options]
```

| Flag                    | Argument             | Default                                   | Meaning                                                                                                                                                                                     |
| ----------------------- | -------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<query>` (positional)  | text                 | required                                  | The search query (a single positional).                                                                                                                                                     |
| `--k`                   | `N`                  | `10`                                      | Final result count.                                                                                                                                                                         |
| `--pool`                | `N`                  | `100`                                     | Per-branch candidates, validated `1..=400`.                                                                                                                                                 |
| `--mode`                | `MODE`               | `hybrid`                                  | `hybrid \| fts \| vector`.                                                                                                                                                                  |
| `--kind`                | `CSV`                | —                                         | Classification kind filter.                                                                                                                                                                 |
| `--topic`               | `CSV`                | —                                         | Topic filter.                                                                                                                                                                               |
| `--project`             | `CSV`                | —                                         | Project filter.                                                                                                                                                                             |
| `--client`              | `CSV`                | —                                         | Client filter.                                                                                                                                                                              |
| `--since`               | `YYYY-MM-DD`         | —                                         | Sessions created on/after (inclusive).                                                                                                                                                      |
| `--until`               | `YYYY-MM-DD`         | —                                         | Sessions created on/before (inclusive).                                                                                                                                                     |
| `--max-sensitivity`     | `LV`                 | `internal`                                | `public \| internal \| private \| sensitive` (legacy aliases: `shareable \| personal \| local-only \| secret-bearing`). A _request_; the server clamps it to the client identity's ceiling. |
| `--group-by-session`    | —                    | off                                       | Roll chunk hits up to sessions.                                                                                                                                                             |
| `--expand`              | `N`                  | `0`                                       | Include N neighbouring chunks around each hit (validated `0..=100`).                                                                                                                        |
| `--with-message`        | —                    | off                                       | Include the parent message text.                                                                                                                                                            |
| `--no-cache`            | —                    | off                                       | Bypass service cache _reads_; the fresh result still lands in the cache.                                                                                                                    |
| `--no-wait`             | —                    | off                                       | Do not block: print the service job handle and return. (The one-shot default waits for the job.)                                                                                            |
| `--hydrate`             | `N`                  | `0`                                       | Hydrate the top N results to full content (validated ≤ 1000).                                                                                                                               |
| `--raw-rows[=branches]` | optional `=branches` | —                                         | Ungrouped rows: bare = flat fused rows; `=branches` = pre-fusion branch rows.                                                                                                               |
| `--text`                | —                    | off                                       | Human-readable output instead of JSON (default output is JSON).                                                                                                                             |
| `--model`               | `NAME`               | `Snowflake/snowflake-arctic-embed-m-v2.0` | Embedding model.                                                                                                                                                                            |
| `--embedder`            | `NAME`               | `auto`                                    | `auto \| fastembed \| st`.                                                                                                                                                                  |
| `--trunc`               | `N`                  | `0`                                       | Truncate vectors to N dims (0 = full).                                                                                                                                                      |
| `--vector-backend`      | `B`                  | `scan`                                    | `scan \| index-fill \| index-fixed`.                                                                                                                                                        |
| `--via-service`         | —                    | seat default                              | Prefer the Atlas service (job protocol). Mutually exclusive with `--standalone` (usage error).                                                                                              |
| `--standalone`          | —                    | seat default                              | Run standalone (delegate to the atlas-search artifact). Mutually exclusive with `--via-service`.                                                                                            |
| `--service-url`         | `URL`                | `http://127.0.0.1:18760`                  | Service base URL; env `ATLAS_SEARCH_URL`, then fleet.toml `[search] url`, override it.                                                                                                      |

Standalone-only engine knobs (`--backend`, `--db`) are deliberately not part of this surface.

### Behaviour

The search is hybrid FTS+vector over the Atlas corpus with the classification filters above — the subset of `atlas-search search`'s flags that translates to the wire request or to routing. Both `--flag value` and `--flag=value` spellings are accepted. Default output is JSON; `--text` renders human-readable output. With `--no-wait` on the service route, the command prints the service job handle and returns instead of blocking for the result.

### Exit codes

- `0` — ok.
- `1` — service-job/backend failure surfaced without a fallback.
- `2` — usage/validation (including `--via-service` with `--standalone`, or `--pool` outside `1..=400`).
- `3` — routing unavailable (no service and no standalone artifact).

### Example

```console
$ fleet search 'queue broker lease' --k 5 --text
```

Runs a hybrid search for "queue broker lease" and prints the top 5 hits as text.

## fleet search get-chunk

```
fleet search get-chunk <chunk-id> [--neighbors N] [--text]
```

| Flag                      | Argument | Default  | Meaning                                               |
| ------------------------- | -------- | -------- | ----------------------------------------------------- |
| `<chunk-id>` (positional) | chunk id | required | The chunk to fetch.                                   |
| `--neighbors`             | `N`      | `0`      | Include N chunks either side **in the same message**. |
| `--text`                  | —        | off      | Human-readable output instead of JSON.                |
| `-h`, `--help`            | —        | —        | Print this verb's own usage.                          |

### Behaviour

Fetches one chunk with its provenance (session, client, sensitivity). The verb parses nothing beyond answering `--help` itself: every other argument is forwarded verbatim to the standalone atlas-search artifact, so atlas-search get-chunk's own options (`--context`, `--backend`, `--db`, `--vecdb`, `--via-service`, `--service-url`) work through this verb unchanged. **`get-chunk` always runs standalone** — it is job-scoped in the service protocol, so it cannot ride the service route; when via-service was _requested_ (flag/env/config — the seat default doesn't count) it prints the loud fallback note first, then delegates to the standalone artifact.

### Exit codes

- `0` — ok.
- `1` — backend failure surfaced without a fallback.
- `2` — usage/validation.
- `3` — routing unavailable (no standalone artifact).

### Example

```console
$ fleet search get-chunk 112081 --neighbors 2 --text
```

Fetches chunk 112081 with two neighbouring chunks on each side, rendered as text.

## fleet search backup

```console
fleet search backup [--date YYYY-MM-DD] [--skip-dedupe] [DATE]
```

The daily backup of the canonical local atlas.db and the Atlas extracts store, ported from the `atlas-backup` shell routine (#14129, the #5670 §8 migration row). Each run snapshots the DB consistently (`sqlite3 .backup`), gzips it deterministically (mtime 0, no stored name), and files it to the laptop backups root (`~/backups/atlas/<DATE>/`), R2 (bucket `supabase-backups`, key `atlas/<DATE>/…`), and Google Drive (`Cloud/cold-store/db-backups/local-atlas/`, via the laptop's rclone `drive` remote). The `~/atlas/extracts/cas/` and `manifests/` trees are archived separately as a deterministic `extracts-<DATE>.tar.gz` to laptop + R2. The laptop copy is restored into staging and every manifest-referenced CAS object's canonical path, byte count, and SHA-256 are verified before the R2 leg is accepted (#3125). Both archives have manifests beside them; DB and extracts dedupe independently, so a changed extracts store is filed even when the DB is unchanged. Each offsite copy is SHA-256-verified against its local archive. Rotation keeps the newest 7 DB dates and newest 7 extracts archives on laptop + R2, preserving an extracts archive even when its DB date rolls out of the DB retention set; Drive retains the newest 4 DB archives. R2 credentials come from Bitwarden Secrets Manager at runtime, by key name only (`cloudflare.r2-backups-*`, `cloudflare.r2-endpoint`); they are never logged.

### Behaviour

Prints exactly one verdict line — `ATLAS-BACKUP <DATE> OK …`, `UNCHANGED …`, or `FAILED …` — and records the DB run plus any extracts verification in `backup-log.md`. A second concurrent run prints the SKIP line and exits 0 (single-instance flock). Runs are idempotent per content hash; DB and extracts dedupe independently, and `--skip-dedupe` forces filing both when their hashes match the last filed archives.

### Exit codes

- `0` — ok, unchanged, or skipped (another run holds the lock).
- `1` — a leg failed, or an early failure (validation, tools, credentials, snapshot).
- `2` — usage error.

## Environment variables

All environment variables read by `pkgs/fleet/crates/fleet-search`:

| Variable                      | Default                                                                                            | Scope / Meaning                                                                                                       |
| ----------------------------- | -------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `ATLAS_SEARCH_VIA`            | seat default                                                                                       | Routing override (`service` or `standalone`); stripped from the standalone child's environment (`client.rs`).         |
| `ATLAS_SEARCH_URL`            | `http://127.0.0.1:18760`                                                                           | Service base URL; overridden by `--service-url`, overrides `fleet.toml` `[search] url` (`client.rs`).                 |
| `ATLAS_SEARCH_TOKEN`          | — (falls back to client config)                                                                    | Per-seat bearer token for the via-service route (`client.rs`).                                                        |
| `ATLAS_SEARCH_SERVICE_CONFIG` | `~/.local/state/atlas-search/service.json`                                                         | Overrides the serving-host marker file path used for laptop-vs-sandbox seat detection (`client.rs`).                  |
| `ATLAS_SEARCH_CLIENT_CONFIG`  | `~/.config/atlas-search/client.json`                                                               | Overrides the mode-`0600` JSON client token file path when `ATLAS_SEARCH_TOKEN` is unset (`client.rs`).               |
| `HOME`                        | required (non-empty)                                                                               | Required to resolve state, config, and token paths; unset or empty `HOME` panics (`#5640`, `client.rs` / `serve.rs`). |
| `ATLAS_MODEL_DIR`             | `~/.local/state/atlas-search/model/<MODEL_REV>` (or HF cache)                                      | Overrides the local Snowflake embedder model snapshot directory (`serve.rs`).                                         |
| `ATLAS_ORT_LIB`               | `~/.local/state/atlas-search/ort/libonnxruntime.so` (or build-time `ATLAS_SEARCH_ORT_LIB_DEFAULT`) | Overrides the `libonnxruntime.so` shared library path (`serve.rs`).                                                   |
| `ATLAS_SEARCH_QVEC_FILE`      | —                                                                                                  | Test hook pointing to a JSON float vector file to bypass live query embedding (`serve.rs`).                           |
| `ATLAS_BACKUP_DB`             | `~/atlas/turso-atlas/data/atlas.db`                                                                | Canonical SQLite database path snapshotted by `fleet search backup` (`backup.rs`).                                    |
| `ATLAS_BACKUP_EXTRACTS`       | `~/atlas/extracts`                                                                                 | Atlas extracts CAS store directory (`cas/` and `manifests/`) (`backup.rs`).                                           |
| `ATLAS_BACKUP_ROOT`           | `~/backups/atlas`                                                                                  | Local backup root directory (`<DATE>/` archives and `backup-log.md`) (`backup.rs`).                                   |
| `ATLAS_BACKUP_R2_BUCKET`      | `supabase-backups`                                                                                 | Cloudflare R2 destination bucket (`backup.rs`).                                                                       |
| `ATLAS_BACKUP_R2_PREFIX`      | `atlas`                                                                                            | Cloudflare R2 key prefix (`backup.rs`).                                                                               |
| `ATLAS_BACKUP_DRIVE_DIR`      | `Cloud/cold-store/db-backups/local-atlas`                                                          | rclone Google Drive destination directory (`backup.rs`).                                                              |
| `ATLAS_BACKUP_SQLITE3`        | resolved from `PATH`                                                                               | Override path to the `sqlite3` binary (`backup.rs`).                                                                  |
| `ATLAS_BACKUP_RCLONE`         | resolved from `PATH`                                                                               | Override path to the `rclone` binary (`backup.rs`).                                                                   |
| `ATLAS_BACKUP_BWS`            | resolved from `PATH`                                                                               | Override path to the Bitwarden Secrets Manager (`bws`) binary (`backup.rs`).                                          |
| `BWS_ACCESS_TOKEN`            | `~/.config/bws/access-token`                                                                       | Bitwarden Secrets Manager access token used to fetch R2 credentials (`backup.rs`).                                    |

## Schedule-registry cross-reference

Operational cadences for `fleet search backup` and the daily Atlas refresh pipeline are tracked in `doc/fleet-schedule-registry.md` (update that registry in the same pass whenever any timer or cron changes):

- **Surface 2 (laptop systemd timers):** `atlas-backup.timer` (`OnCalendar=*-*-* 04:47:00`, `Persistent=true`, `RandomizedDelaySec=15m`, `TimeoutStartSec=90m` — Home Manager `nixos/home/laptop-backups.nix`, `#1515`).
- **Surface 1 (Muse cron):** `atlas-update-cycle-daily` (`daily@07:02:12`, enabled — daily ingest of laptop session stores into the canonical Atlas store, delta publish to Turso `atlas`, Modal embedding, and shard re-materialization; restored 2026-12-24, `#30767`).
