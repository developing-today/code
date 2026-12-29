# drive-door

The fleet's hosted **read** door to the Google Drive patch-exchange
folders (the `@gdrive-patch-series` exchange), built 2026-12-08.
Seat egress and the Workspace connector have both proven unreliable
for Drive reads — downloads timing out, files arriving at 0 bytes —
so the integrator and the landing lanes read Drive from Cloudflare
instead, through a dedicated service account. This package is that
door: a standalone Worker in the fleet-conductor-hosted shape
(CF-1 versions standard, fleet-hosted tenancy-style caller auth).

## Surface

- `GET /health` (alias `GET /`) — unauthenticated: Worker version
  (`VERSION` var, falling back to `CF_VERSION_METADATA.id` from the
  `[version_metadata]` binding or `"unknown"`) + whether the Drive
  credential is configured. Health always answers: an unconfigured
  door is a deployed door, not a down one.
- `GET /version` — unauthenticated: `{ ok, service, version }` (same
  `VERSION` / `CF_VERSION_METADATA.id` resolution).
- `GET /v1/roots` — authenticated (route `drive:read`): the four
  exchange roots the door serves (antigravity, code, published,
  fleet — ids in `src/index.ts`).
- `GET /v1/folders/<id>/children` — authenticated: every
  non-trashed child of the folder, all pages followed.
- `GET /v1/files/<id>` — authenticated: one file's metadata.
- `GET /v1/files/<id>/content` — authenticated: one file's bytes,
  streamed through (`alt=media`), never buffered whole.
- Error responses (`src/index.ts`): non-`GET` requests to any known
  route return `405` (`{ error: "method not allowed" }`), unknown
  paths return `404` (`{ error: "not found" }`), and upstream Drive
  API failures return `502` (`drive_api_failed`).

## Auth posture — two fail-closed gates

1. **Caller gate** (`src/auth.ts`): `Authorization: Bearer <token>`
   whose SHA-256 is a key of the `CALLER_TOKEN_SHA256` table,
   scoped to route `drive:read`, active. Absent/empty/malformed
   table → 503; bad or under-scoped token → 401. Nobody is
   authorized by default, ever.
2. **Credential gate**: until the `GOOGLE_SA_KEY_JSON` Worker secret
   is installed, every Drive route answers `503
credential_not_configured`. A malformed installed secret answers
   `503 credential_invalid` on the first Drive route.

The service account (`drive-door-reader`) holds the
`drive.readonly` scope and a Viewer share on exactly the four
exchange roots — root shares cover descendants, including `claims/`
and `published/`. No other grant exists. The key lives in the vault
by the name `drive-door.service-account-key`, is installed as the
Worker secret from there, and never appears in this repo.

## Seat client

`drive-door-cli.ts` (bun): `roots`, `list <folder-id>`,
`get <file-id>`, `download <file-id> <output-path|->`. Base URL
`DRIVE_DOOR_URL` or the deployed default; caller token from
`DRIVE_DOOR_TOKEN` or resolved by name (`drive-door.caller-token`)
through `fleet secrets get`. The gdrive-patch-series skill names
this door the preferred Drive read route, with `hatch_gws_cli` as
the fallback; the exchange contract itself is unchanged.

## Deploy / rollback

CF-1 versions standard only: pushes to `main` touching
`pkgs/fleet/drive-door/**` or `.github/workflows/drive-door-deploy.yml`
(plus `workflow_dispatch`) run `.github/workflows/drive-door-deploy.yml`,
which delegates to `.github/workflows/cf-worker-versions-release.yml`
(`worker: drive-door`, `operation: deploy`,
`record_workflow: drive-door-deploy.yml`). The shared workflow runs
`bun test && bun run typecheck`, stages the exact merge commit, gates on
`/health` (`"service":"drive-door"`) and `/version`, promotes, and records
the deployed SHA; rollback is a version promotion in
`.github/workflows/cf-worker-versions-release.yml`.
`wrangler deploy` is refused by the package script. Caller
provisioning installs the `CALLER_TOKEN_SHA256` table (a secret
text binding in the versions model):
`{ "<sha256hex>": { "label": "...", "routes": ["drive:read"],
"active": true } }` — the caller token's plaintext lives in the
vault by the name `drive-door.caller-token`; only its SHA-256 is
configured on the Worker.

## Tests

`bun test` (test/) with a stubbed Google/Drive fetch and a
throwaway RSA key generated in-test; `bunx tsc --noEmit`
typechecks. Oracles: fail-closed caller auth; the credential gate
answering `503 credential_not_configured` until the secret lands;
children listing as the union of all pages; content streamed with
its upstream bytes and content type; a refused token exchange
answering 502 and caching nothing.

## Schedule / cron posture

`wrangler.toml` declares no `[triggers]` / `crons` and `src/index.ts`
exports no `scheduled` handler — `drive-door` is strictly a
request-driven read door. There is no separate nightly CI schedule for
this package; tests and typechecks run inside
`.github/workflows/cf-worker-versions-release.yml` on deploy. Fleet-wide
recurring schedules are tracked in `doc/fleet-schedule-registry.md`.

## Follow-up (owed once the service account exists)

Install `GOOGLE_SA_KEY_JSON` from the vault copy, then verify
end-to-end: list `published/` and count (~805 series expected),
download one `MANIFEST.json` (parses, status ready), download one
`.patch` and verify it against its folder's `SHA256SUMS`.
