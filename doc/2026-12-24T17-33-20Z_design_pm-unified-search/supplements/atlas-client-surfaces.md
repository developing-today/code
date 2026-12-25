# Supplement: Atlas client surfaces — the `id` verb and the Launchpad surface (#31062)

Completion record for the two client surfaces of Drew's 2026-12-24
20:05 CST directive ("Atlas should have its own worker and be
automatically ingesting all the data routinely. Id the binary and
launchpad should expose access to this interface"), follow-on to the
Launchpad Atlas filter (#30921, design in
[launchpad-atlas-ceiling.md](launchpad-atlas-ceiling.md)).

## What landed

### The `id` binary — PR #31267, merged `ef0a016047c55de80a8237e1735d9b7bffc4c876`

`id atlas search <words...>` — an operator client of the hosted
atlas-search Worker:

```bash
ID_ATLAS_TOKEN=<gate token> id atlas search --limit 5 --json atlas ingest
```

- `POST /v1/search` on the Worker (default origin
  `https://atlas-search.developing-today.workers.dev`; `--url` /
  `ID_ATLAS_URL` overrides; the gate token travels as a bearer
  header via `--token` / `ID_ATLAS_TOKEN`, vault name
  `atlas.search-worker-gate-token`). Body `{query, k}`, with
  `no_cache` / `realtime` present only when the flags are set.
- Operator scope, by construction: the request type carries no user
  field at all, so the answer is the unscoped one the Worker pins
  for gate-token callers — the existing unscoped path, unchanged and
  unweakened. The per-user Launchpad ceiling lives on the pm-search
  door's `launchpad:search` route and in the Atlas search path
  itself (#30921); nothing in this verb can state a user, so nothing
  here can widen or narrow that policy.
- An answer whose `result.status` is not `done` is refused, never
  served as a partial (the PM door's rule). Worker refusals surface
  in the Worker's own `{error: {code, message}}` words. No token →
  an error before any call, naming the two ways to supply one.
- Output: text groups results by the session each chunk came from
  under an `atlas search "<query>" results=<N> ceiling=<CEILING>`
  header; `--json` prints one `{query, effective_ceiling,
  effective_corpora, groups}` object with full chunk texts.
- Bookkeeping that travels with a new verb, landed in the same PR:
  the README CLI Commands table and the id book's command-family
  map list `atlas`; the five count-bearing book files state the
  live Clap tree (51 top-level commands and 239 leaf commands,
  recount 2026-12-24, which also corrected a one-leaf drift in the
  hand-maintained totals); `book/reference/cli.md` gained the Atlas
  search section its family map links to; the atlas-search book's
  consumer table gained the verb's row.

### Launchpad — PR #31269, merged `744621c64c5de1a34f2565deac293df5a210c52b`

The scoped client from #31003 (`AtlasSearch` + the AppSession graph
identity) now has a real screen:

- `AtlasSearchActivity` (manifest-declared) opens from a new
  **Atlas** nav action in `LaunchpadActivity`, which hands it the
  account badge's signed-in graph identity; without one, the
  activity resolves the session itself with the same
  `AppSession.check` the badge runs.
- `AtlasSearchScreen` is the display-state mapping as a pure class:
  NOT_CONFIGURED / CHECKING / SIGNED_OUT / READY / SEARCHING /
  RESULTS / EMPTY / FAILED. The non-result states render as states,
  not errors — an unconfigured build, a signed-out user, and a
  refused answer (scope echo mismatch, failed Atlas group) each get
  their own message, the refusal carrying its reason.
- The standing scope note on the surface states the visibility
  model in its own terms (Drew, 2026-12-24 20:04 CST): nearly
  everything is public, user settings included; **group comms and
  messages are unlisted for non-admins**. Enforcement stays where
  #30921 put it — in the Atlas search path and at the door; the
  surface only renders the outcome it is handed, and the client
  still refuses any answer that does not echo the scope it ran
  under.
- Enablement in code/config (issue item 2c + the repo side of 2b):
  `build-release.sh` passes `-PlaununchpadAtlasDoorUrl` (the door's
  public URL, literal) and `-PlaununchpadAtlasDoorToken` from the
  `LAUNCHPAD_ATLAS_DOOR_TOKEN` env var when the build host provides
  one — absent it, the build stays unconfigured and the surface
  never calls out; `id-explorer-deploy.yml` forwards that
  repository secret into the release build; the door's
  `wrangler.toml` documents the caller-table row (a
  `CALLER_TOKEN_SHA256` entry scoped `["launchpad:search"]`,
  plaintext vaulted as `pm-search.launchpad-app-token`).

## Verification evidence

- **#31267 (Rust):** org-run on the PR head, run
  [51717966143](https://github.com/developing-today/code/actions/runs/51717966143)
  — `cargo test -p id-cli` (1078 passed, 0 failed, incl. the two
  bookkeeping guards the verb initially tripped, fixed forward on
  the branch) and `cargo check -p id`, both legs success. An
  earlier run
  ([51715339892](https://github.com/developing-today/code/actions/runs/51715339892))
  caught the two guards failing on the branch's own bookkeeping;
  that failure is the fix-forward's record.
- **#31269 (Android):** the repo's Android route on the PR branch,
  run
  [51715310429](https://github.com/developing-today/code/actions/runs/51715310429)
  — `id-launchpad-android-tests` full (main tier): Launchpad unit
  tests (`:launchpad:testDebugUnitTest` + `:launchpad:testReleaseUnitTest`,
  incl. `AtlasSearchTest` and the new `AtlasSearchScreenTest`) and
  the unsigned debug build, success. This is issue item 4's deciding
  run for the app code.
- **Emulator surface check (on main, post-merge):** run
  [51720892242](https://github.com/developing-today/code/actions/runs/51720892242)
  — success. The driver reached the surface through the app's own
  Atlas nav action, and the screen rendered the expected CI state
  on open and after a search attempt (`isn't enabled in this
  build` — the not-configured state, since no door token is
  installed in CI): `ATLAS SURFACE RENDERED`. The check's first
  main run ([51720065753](https://github.com/developing-today/code/actions/runs/51720065753))
  failed in the check tooling itself — it started the
  exported=false surface directly and died on a SecurityException —
  filed as #31370 and fixed forward by PR #31371 (merged
  `5fb0a6524cdb9723e4e5957ef3541eae411a97fa`): the check now starts
  the exported LaunchpadActivity and taps the Atlas nav action,
  the real user path.

## What remains (operator / design steps, unchanged from the issue)

#31062 stays open for these; none of them is code in this repo:

- **(2a)** The atlas-search **service** config for client
  `cf-worker` gains `launchpad: true` and
  `ceiling_cap: secret-bearing` — a mode-0600 config file on the
  service host, not repo content.
- **(2b)** Mint the Launchpad door token, vault it as
  `pm-search.launchpad-app-token`, add its SHA-256 row (scoped
  `launchpad:search`, active) to the door's `CALLER_TOKEN_SHA256`
  secret, redeploy the door, and install the same plaintext as the
  `LAUNCHPAD_ATLAS_DOOR_TOKEN` repository secret.
- Until (2a)+(2b) land, scoped searches fail closed at the door or
  the Worker echo verification — never unscoped.
- **(3)** Identity-token hardening: the app's signed-in session
  (id-hosted) vouching for the graph identity, so a leaked app
  token cannot impersonate another user — a design item to settle
  before the feature is enabled for real users.
- **#30923** (owner stamping at ingest) still gates the own-data
  class being non-empty on unstamped stores; scoped answers say so
  on the envelope.
