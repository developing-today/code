# PR Metadata Replication API (`fleet-git-rehost`, `#32402`)

Read-only, freshness-tagged PR metadata routes served by `https://git.security.cab`
under `/api/v1/<owner>/<repo>/pulls/*`, backed by versioned R2 objects exported
from the `#8580` D1 mirror (`pkgs/github-ci/worker/`).

These routes extend the IC-1 contract (`#32234`) without giving
`fleet-git-rehost` direct database access.

## Endpoints

All endpoints are read-only (`GET` only; other methods return `405`). Invalid
paths, cursors, limits, kinds, or SHAs return `400` with `cache-control: no-store`
and `error` set to `invalid_repo`, `invalid_pull_number`, `invalid_limit`,
`invalid_cursor`, `invalid_kind`, or `invalid_head_sha`; unknown repos or routes
return `404` (`repo_not_found`, `pull_not_found`, or `not_found`).

### 1. Pull request detail

```
GET /api/v1/<owner>/<repo>/pulls/<number>
```

Normalized PR payload now includes:

| Field            | Type                         | Notes                                                                |
| ---------------- | ---------------------------- | -------------------------------------------------------------------- |
| `body`           | `string \| null`             | PR description (public repos only; `null` if unavailable)            |
| `body_available` | `boolean`                    | Explicit indicator distinguishing empty string `""` from absent body |
| `visibility`     | `"public" \| string \| null` | Repository visibility from manifest                                  |

Successful responses return `200` with `ok`, `repo`, the normalized PR fields,
`stale`, `generated_at`, and `source_provenance`. Missing or non-public PRs
(`visibility !== "public"`, `private: true`, or `is_private_fork: true`) are
omitted from `GET /api/v1/<owner>/<repo>/pulls` and return `404` with
`cache-control: no-store` and `{ok: false, error: "pull_not_found", stale,
generated_at, source_provenance}` on single-PR lookups.

### 2. Comments (issue + inline review comments)

```
GET /api/v1/<owner>/<repo>/pulls/<number>/comments?kind=all|issue|review&cursor=&limit=
```

Reads `${owner}/${repo}/pulls-meta/<number>.json` from R2.

- `kind`: `all` (default), `issue`, or `review`.
- `limit`: `1..100` (default `50`).
- `cursor`: opaque base64url keyset cursor sorted by `(created_at ASC, id ASC)`.
- Response envelope:
  - `ok`, `repo`, `number`, `kind`
  - `completeness`: `"unavailable" | "partial" | "complete"`
  - `stale`: `boolean`
  - `source`: `"unavailable" | "pulls_meta_manifest"`
  - `generated_at`: ISO-8601 timestamp or `null`
  - `comments`: array of normalized comment objects preserving `id`, `kind`,
    `body`, `author`, `html_url`, `created_at`, `updated_at`, `edited` (boolean).
    Inline `review` comments also include `path`, `line`, `side`, `commit_id`,
    `in_reply_to_id`, `thread_id`, and `thread_resolved`.
  - `next_cursor`: string or `null`

### 3. Reviews

```
GET /api/v1/<owner>/<repo>/pulls/<number>/reviews?cursor=&limit=
```

- Sorted deterministically by `(submitted_at ASC, id ASC)`.
- Preserves `id`, `state` (uppercased, e.g., `APPROVED`, `CHANGES_REQUESTED`,
  `COMMENTED`, `DISMISSED`), `body`, `author`, `commit_id`, `html_url`,
  `submitted_at`, `dismissed_at`, `edited`.
- Returns the same `completeness`, `stale`, `source`, `generated_at`,
  `next_cursor` envelope.

### 4. Head-SHA-bound check summaries

```
GET /api/v1/<owner>/<repo>/pulls/<number>/checks?head_sha=<sha>&cursor=&limit=
```

- `head_sha`: optional 7–40 hex commit SHA (matched case-insensitively as an
  exact match or prefix of the mirrored `head_sha`).
- Checks are bound strictly to the mirrored `head_sha`: deleted entries and
  entries whose `head_sha` differs from the mirrored `head_sha` are excluded,
  and remaining checks are sorted deterministically by `source:name` ASC then
  `id` ASC.
- When `pulls-meta/<number>.json` is absent or unreadable, the API returns
  `completeness: "unavailable"`, `source: "unavailable"`, `stale: true`,
  `head_sha: null`, `requested_head_sha`, `head_sha_mismatch: false`,
  `checks: []`, and `next_cursor: null`.
- When `pulls-meta/<number>.json` is present and the caller requests a
  `head_sha` that does not match the mirrored `head_sha` (or the manifest's
  `head_sha` is `null`/empty), the API returns:
  - `head_sha_mismatch: true`
  - `head_sha`: mirrored SHA (or `null`)
  - `requested_head_sha`: requested SHA (lowercased)
  - `checks: []`
  - `next_cursor: null`
    This prevents check results for SHA A from ever being presented as SHA B.
- Check entries normalize both `check_run` and commit `status` sources:
  `id`, `source`, `name`, `app_slug`, `status`, `conclusion`, `summary`,
  `details_url`, `started_at`, `completed_at`, `updated_at`, `head_sha`.

## Differences vs GitHub REST API

1. **Read-only mirror**: mutations never happen on `git.security.cab`. A stale
   replica never authorizes a GitHub write or merge.
2. **Unified comments route**: issue conversation comments and inline review
   comments share `/comments?kind=all|issue|review` with a `kind` discriminator
   instead of requiring separate `/issues/<n>/comments` and `/pulls/<n>/comments`
   calls.
3. **Explicit completeness & freshness**: missing or corrupt
   `pulls-meta/<number>.json` returns `completeness: "unavailable"`,
   `stale: true`, `source: "unavailable"`, and empty results instead of silently
   masquerading as an empty conversation.
4. **Head-SHA mismatch protection**: `/checks?head_sha=...` refuses to return
   checks belonging to a different commit SHA and flags `head_sha_mismatch: true`.
5. **Deleted items filtered by default**: deleted comments and reviews are
   excluded from API responses rather than returning tombstones.
6. **`edited` boolean**: derived explicitly from `updated_at > created_at` (or
   upstream flag).
7. **No Actions logs or artifacts**: check summaries store metadata and
   `details_url` only.

## Visibility & Authorization Rules

- **Public R2 export only**: `export_pr_metadata.py` writes manifests solely for
  records with `visibility == "public"` and rejects private repos and private
  forks.
- **Worker fail-closed guard**: `api.js` enforces `isPublicPull()` on
  `/pulls`, `/pulls/<number>`, and `/pulls/<number>/{comments,reviews,checks}`.
  Non-public records return `404` with `cache-control: no-store`.
- **D1 mirror redaction (`#8580`)**: `pkgs/github-ci/worker/src/mirror.ts`
  stores `body` and check `summary` as `NULL` whenever repository visibility is
  not `"public"`.
- **Private repositories**: remain exclusively on the authenticated Fleet path.

## Retention, Edits & Deletion Monotonicity

- **Mirror tables (`pkgs/github-ci/worker/mirror.sql`)**:
  - `github_mirror_pull_requests`: adds `body`, `visibility`
  - `github_mirror_pr_comments`: `issue` and `review` comments with thread fields
    and `deleted_at`
  - `github_mirror_pr_reviews`: review states, bodies, `submitted_at`, `dismissed_at`
  - `github_mirror_check_summaries`: head-SHA-bound `check_run` / `status` metadata
- **Monotonic edit guard**: comment edits and check summary updates only apply
  when `excluded.gh_updated_at >= stored.gh_updated_at` and (for comments)
  `deleted_at IS NULL`.
- **Monotonic delete guard**: comment deletion records a marker in
  `github_mirror_deleted_notes`, sets `deleted_at`, and clears `body` to `NULL`
  so delayed redeliveries cannot resurrect deleted text.
- **Dismissed review guard**: once `dismissed_at IS NOT NULL`, delayed
  submitted/edited deliveries cannot regress state away from `DISMISSED`.
- **Check summary size cap**: `summary` text is clamped to 4,096 characters.
  GitHub Actions logs and artifacts are skipped entirely.

## Standalone Exporter

```bash
python3 infra/github-backup/bin/export_pr_metadata.py \
  --repo developing-today/code \
  --input-json snapshot.json \
  --output-dir ./out \
  --source-provenance github-hosted-sync \
  --completeness complete \
  --stale-after-seconds 3600
```

Pass `--dry-run` to validate and inspect the JSON summary without writing files.
All arguments follow the `#3352` strict operator script argument contract
(unknown flags, stray positionals, and valueless options exit `2`).
