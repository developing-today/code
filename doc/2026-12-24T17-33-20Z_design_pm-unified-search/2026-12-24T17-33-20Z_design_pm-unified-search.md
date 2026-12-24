# PM unified search — design record (#30595)

Created 2026-12-24 · Issue [#30595](https://github.com/developing-today/code/issues/30595) ·
Programme: Unified PM/ID platform (epic #25896, goal_80761ea8c497) ·
Order: Drew, 2026-12-24 — "Make a new pm APK that has a search which
checks all of atlas and other sources."

## Shape

Three pieces, one rule: **the APK holds no fleet credentials.** All
search runs through a backend door that holds each source's credential
as a Worker secret and fans out per source.

```
PM Android app (today.developing.pm)
  └─ POST /search  ──►  pm-search-door Worker (Cloudflare)
                          ├─ Atlas     → CF AI Search `ask-the-ledger` (CF API token)
                          ├─ Drive     → drive-door Worker (caller token)
                          ├─ GitHub    → api.github.com search (vaulted token)
                          ├─ ID graph  → not_wired (no HTTP query surface)
                          └─ Fleet     → not_wired (no public search surface)
        ◄── { query, groups: [ { source, status, note, results[] } ] }
```

The app renders one section per source group, labelled with the source
name and its note (including the Atlas snapshot date — see below), and
opens the underlying item when the source provides a URL.

## Source inventory — verified live 2026-12-24

### 1. Atlas via `ask-the-ledger` — WIRED, first-class and complete

- Cloudflare AI Search instance `ask-the-ledger`, account
  `234b866b99ce2b142d7963d8d139cbfa`. Its index is exactly the
  `atlas-ledger-snapshots` R2 bucket — the whole of Atlas as published:
  11 items (`_manifest.json` + `ops/provider-quota-registry.md`,
  `ops/quota-view.md`, `ops/quota-burn-plan-current.md`,
  `ops/idea-register.md`, `ops/cloud-ideas-log.md`,
  `ops/stewardship-cycle-log.md`, `ops/subscription-tracker.md`,
  `ops/provider-auth-renewal.md`, `ops/remote-gui-access-runbook.md`,
  `ops/pm-ports-registry.md`).
- **No public endpoint is configured.** The instance answers only
  through the authenticated Cloudflare API:
  `POST /accounts/<acct>/ai-search/instances/ask-the-ledger/search`
  (and `/chat/completions`). The backend holds the account API token
  (vault name `cloudflare.api-token-account-wide`) as a Worker secret
  and calls the search route. Verified from the seat 2026-12-24: a
  `provider quota registry` query returns ranked chunks with
  `item.key`, `item.timestamp`, `score`, and full chunk text.
- **Staleness, stated plainly:** the indexed snapshot's
  `generated_at` is **2026-11-05T16:07:49Z**. The Atlas publisher
  stopped on 2026-11-05; restoring it is tracked separately (R2
  migration phase 2, `~/workspace/r2-migration/PHASE2.md` §4 in the
  hatch workspace). Until then Atlas answers are accurate to
  2026-11-05. The backend stamps every Atlas group with
  `note: "Atlas snapshot: 2026-11-05"` and the app shows that label
  on the Atlas section. This is a data-freshness fact, not a search
  defect: the index is complete over what was published.

### 2. Drive patch exchange via `drive-door` — WIRED (name match)

- Existing Worker `drive-door`
  (`https://drive-door.developing-today.workers.dev`, source
  `pkgs/fleet/drive-door`), a scoped **read** door over the four
  patch-exchange roots (published / landed / superseded / claims) via
  the `drive-door-reader` service account (`drive.readonly`).
- The door has **no search endpoint** — routes are `/v1/roots`,
  `/v1/folders/<id>/children`, `/v1/files/<id>`,
  `/v1/files/<id>/content`, behind its caller-token gate (vault name
  `drive-door.caller-token`). The backend therefore lists each root's
  children (the door follows all pages), matches the query against
  folder/file names, and caches listings for 600 s (Cache API) so a
  search does not re-walk ~8k folders per keystroke. Results carry
  the Drive `webViewLink` when the metadata provides one, so items
  open in Drive.
- Honest limit: this is name match over the exchange folders, not
  full-text Drive search, and it covers only the four exchange roots
  the door is shared on — not Drew's whole Drive. Widening it means a
  new door grant, not a code change here.

### 3. GitHub — WIRED

- `GET api.github.com/search/issues?q=repo:developing-today/code
  <query> is:issue` and `GET api.github.com/search/code?q=
  repo:developing-today/code <query>`, merged into one GitHub group
  (issues first). Credential: the vaulted user token by the name
  `github.project-token`, held as Worker secret `GITHUB_TOKEN`.
  Verified from the seat 2026-12-24: code search returns results;
  issue search requires the `is:issue` qualifier (now encoded in the
  backend's query builder). Results link to `html_url`.

### 4. ID graph — STUBBED (`not_wired`)

- The hosted ID graph syncs peer-to-peer (WebSocket / iroh) and the
  Launchpad reads its own catalog; **no HTTP query/search door exists
  today** that a backend could call with a scoped credential.
- The backend returns the group with `status: "not_wired"` and a note
  saying so — never a silently empty group. Follow-up: an id-hosted
  read-only `/search` route (or an explorer index door) with a scoped
  token, then this group flips to wired with no app change.

### 5. Fleet queue / decisions — STUBBED (`not_wired`)

- `fleet-hosted` exposes queue and decision doors behind tenancy
  auth for fleet clients; there is no public or PM-scoped search
  surface, and the PM app must not hold tenancy credentials.
- Same contract as the ID graph: explicit `not_wired` group.
  Follow-up: a read-only fleet search route on fleet-hosted scoped
  `pm:search`, then wire here.

## Backend contract (`pm-search-door`)

Conventions follow `drive-door` / `r2-drive-mover`: one Worker,
`wrangler.toml` bindings, every credential a Worker secret installed
by vault name at deploy time, fail-closed caller gate.

- `GET /health` — unauthenticated: `{ ok, service, version }` +
  which source credentials are configured (booleans only).
- `GET /version` — unauthenticated.
- `POST /search` — caller gate: `Authorization: Bearer <token>` whose
  SHA-256 is an active key of the `CALLER_TOKEN_SHA256` table scoped
  `pm:search` (the drive-door pattern). Absent table → 503; bad
  token → 401. Body: `{ "query": string, "perSource"?: number }`.
  Response:
  ```json
  {
    "query": "…",
    "generatedAt": "ISO-8601",
    "groups": [
      { "source": "atlas", "label": "Atlas",
        "status": "ok" | "error" | "not_wired",
        "note": "Atlas snapshot: 2026-11-05",
        "results": [ { "title": "…", "snippet": "…",
                       "url": "https://…" | null,
                       "score": 0.93, "updatedAt": "ISO-8601" } ] }
    ]
  }
  ```
- Fan-out: all wired sources queried in parallel
  (`Promise.allSettled`), 8 s per-source timeout. A failing source
  returns its group with `status: "error"` and the failure in `note`;
  one source's failure never fails the whole search.
- Secrets (Worker secrets, by vault name): `CF_API_TOKEN`
  (`cloudflare.api-token-account-wide`), `GITHUB_TOKEN`
  (`github.project-token`), `DRIVE_DOOR_TOKEN`
  (`drive-door.caller-token`), `CALLER_TOKEN_SHA256` (table whose
  single active entry is the PM app token, vaulted as
  `pm-search.app-token`). The app token is an abuse/rate token for a
  personal fleet door, not a fleet credential: the fleet credentials
  above never leave the Worker.

## Android app (`pkgs/pm-search/android`)

- Follows the ID Launchpad module patterns
  (`pkgs/id/android/launchpad`): AGP 8.7.3, Kotlin 2.0.21,
  compileSdk/targetSdk 35, minSdk 26, Java 17, identity from
  `release.properties`, `signingConfig = null` (external signing —
  AGP's debug key is never used).
- Package `today.developing.pm`, app label **PM**, unit name `pm`.
  v0.1.0: `versionCode 1`, `versionName 0.1.0`.
- One activity, framework widgets only (no Compose, no network
  library): a search field, grouped results in a scroll view, source
  section headers with the group's note, tap-to-open via
  `ACTION_VIEW` for URL results; Atlas results (no URL) expand to
  the full chunk text in place. Backend URL + app token arrive as
  `BuildConfig` fields from the build environment
  (`PM_SEARCH_BACKEND_URL`, `PM_SEARCH_APP_TOKEN`) — never literals
  in source.
- Permissions: `INTERNET` only.

## Release (fleet grammar)

- Tag `pm/v0.1.0` on the merged commit; GitHub release titled
  `pm-v0.1.0` carrying `PM-0.1.0.apk`, `SHA256SUMS`, `latest.json`
  (schema 1, mirroring the Launchpad's: package, versionCode,
  versionName, commit, sha256, size).
- Build runs in GitHub Actions (`.github/workflows/pm-search-release.yml`):
  JDK 17 + Gradle 8.11.1 (the Launchpad workflow's pinned route),
  `assembleRelease` unsigned, then signed in-workflow.
- **Signing posture (v0.1.0 decision, recorded):** the Launchpad's
  shared Android key lives on a signer host whose channel is down,
  and it signs only the Launchpad package. PM gets its **own**
  keystore, generated for this app, custodied in the vault by the
  name `pm-search.signing-keystore` (base64) with its passwords under
  `pm-search.signing-*`, and installed as GitHub Actions secrets for
  the release workflow only. Migrating PM signing to a signer host
  alongside the Launchpad's is a follow-up, not a v0.1.0 blocker.

## Verification plan (evidence in `supplements/`)

- `supplements/backend-live-responses.md` — recorded live responses
  from the deployed Worker: one Atlas query, one GitHub query, one
  Drive query, plus the `/health` source-configuration readback.
- `supplements/apk-build-record.md` — the Actions run, `apksigner
  verify --print-certs` and `aapt dump badging` output for the
  shipped APK, and the release asset list with digests.
- Install/run: no Android device route is reachable from this seat
  (the laptop channel is down), so v0.1.0 verification is the signed
  build + signer/aapt inspection, stated as such — no emulator or
  device claim is made.
