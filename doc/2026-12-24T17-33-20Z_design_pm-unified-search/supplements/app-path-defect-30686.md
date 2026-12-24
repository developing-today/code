# App-path defect — search failed from the app (#30686)

Recorded 2026-12-24. Drew's report (12:29 CST): "The search doesn't
work." — in the shipped PM app. The #30595 verification had only ever
called the backend from the seat; the app→door path from a device was
never exercised. This supplement records what was actually broken,
what was not, the fix, and the verification — including the parts
verified by replaying the shipped APK's own request byte-for-byte in
shape.

## What was NOT broken

- **Token.** The shipped PM-0.1.1.apk's baked-in `APP_TOKEN`
  (extracted from its dex string table; the constant-folded
  `Bearer …` string matches `'Bearer ' + APP_TOKEN` exactly) is
  byte-identical to the vaulted `pm-search.app-token`; sha256
  `fe61c8857f7b2cb680e79b307479c8ee854d664f9256b55bdd9143021791c589`
  both ways — i.e. the door's gate table key is the app's token.
- **Endpoint + shape.** The APK's `BACKEND_URL` is
  `https://pm-search-door.developing-today.workers.dev`; the app
  POSTs `/search` with `{"query": …, "perSource": 8}`. Replaying that
  exact request from the seat returns HTTP 200 with grouped results.
- **Manifest / parsing.** `INTERNET` permission is declared; the
  response shape (`groups[]` with `label/status/note/results[]`)
  matches the app's parser; a Dalvik user-agent replay also returns
  200 (no UA filtering at the door).

## Root cause: cold Drive listings vs the app's read timeout

The door's Drive source enumerated every drive-door root's full
children listing **sequentially**, cached in the **Cache API — which
is per-colo** with a 600 s TTL. A phone caller therefore met a cold
cache on essentially every search. Measured from the seat against
drive-door directly:

| root listing        | time   | size   |
| ------------------- | ------ | ------ |
| published children  | 17.7 s | 3.6 MB |
| claims children     | 8.1 s  | 1.4 MB |
| landed children     | 1.9 s  | 104 KB |
| superseded children | 1.7 s  | ~0     |

Sequential cold listings alone sum to ~26 s+ before the remaining
roots, against the app's 30 s read timeout; with phone latency the
app threw `SocketTimeoutException` and showed "Search failed".
Measured cold `/search` TTFB from the seat: 21–22 s (vs 3.5 s warm).
The seat-side verification in #30595 warmed its own colo's cache and
never saw this path.

## Fix (PR #30703, merge `69338c1b79a9`; door version `a5823072`)

- **Door — KV snapshot.** Drive listings now live in a KV snapshot
  (`DRIVE_LISTINGS_KV`, namespace `pm-search-drive-listings`
  `b28655b021c445849fe1297f3c3423a8`): globally replicated, so reads
  are warm in every colo. Stale snapshots are served while a refresh
  runs in the background (stale-while-revalidate); a `*/10 * * * *`
  cron trigger (registry row added in the same PR) keeps the
  snapshot fresh; roots are fetched **in parallel** when a build
  happens; only the matcher's fields are stored (snapshot: 2.65 MB,
  verified via the KV REST API). `/health` reports `driveKv`.
  (While the fix was in flight, another lane landed a partial
  mitigation on main — parallel Cache API listings; the merge-up
  kept the KV design, which subsumes it: parallel and warm in every
  colo, not parallel-but-cold per colo.)
- **App — PM 0.1.2** (versionCode 3, tag `pm/v0.1.2`, release run
  51648575919): read timeout 30 s → 60 s as belt-and-braces for a
  first-ever snapshot build. The shipped APK was re-verified after
  download: `latest.json` (versionCode 3, commit `69338c1b7`),
  sha256 matches the release record, dex token identical to 0.1.1's.

## Verification (live door, app-exact request shape)

| call                                                                | result                                                                                                                         |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| first `/search` after deploy (KV empty → in-request parallel build) | 200, TTFB 27.0 s — once, globally                                                                                              |
| warm `/search` ×2 ("provider quota registry")                       | 200, 11.5 s / 8.7 s total, all groups ok                                                                                       |
| `/search` "id caps conformance"                                     | 200, 14.2 s; drive group 8 results from the snapshot (first: `20261223-150625z-id-caps-conformance-query-surface-proptest-v1`) |
| Dalvik UA replay                                                    | 200, 8.4 s                                                                                                                     |
| `/health`                                                           | version `a5823072…`, `driveKv: true`, all sources true                                                                         |

## Residual latency (noted, not this defect)

Warm `/search` totals vary with the two Atlas upstreams, measured
directly: atlas-search 8.2–8.8 s per call, ask-the-ledger (CF AI
Search) 8.2–13.5 s per call; they run in parallel, so the door's
total tracks the slower one. A later warm replay the same hour
returned in 3.7 s total, so the range observed is ~4–14 s. That is
a performance characteristic of those services, not the reported
break — every replay completes well inside the app's 60 s budget —
and it is recorded here so a future latency pass starts from
measurements, not impressions.

## Emulator check (device-path proof)

Workflow `.github/workflows/pm-search-emulator-check.yml` (manual
dispatch) builds + signs the release APK from main, installs it on
an API-35 x86_64 emulator, and drives the real UI via the driver
`pkgs/pm-search/android/emulator_search_check.py` (type the query,
tap Search, poll the hierarchy for the app's own results status).

**Run [51655319000](https://github.com/developing-today/code/actions/runs/51655319000)
— SUCCESS.** The driver printed `SEARCH RENDERED RESULTS`; the
final UI dump (artifact `pm-emulator-evidence`, with screenshot)
shows the app displaying **"32 result(s) across 6 sources."** for
the query `provider quota registry`, the Atlas (live) group
populated with real hits (e.g. `muse:753bf82c-… · 0.12` quoting the
quota registry). That is the shipped 0.1.2 code path — install,
launch, type, search, render — against the live door, end to end.

Getting the harness itself green took five iterations, all harness
faults, none in the app: bad action pins written from memory
(run 51648696931; fixed in PR #30729 — resolve pins via the GitHub
API, never from memory); `set -o pipefail` illegal under the
runner's `/usr/bin/sh` (51650797895; PR #30748); the runner executes
the script block line-by-line, shredding an inline python heredoc
(51652023147; driver moved to a file, PR #30756); the Material
theme's all-caps button text defeating an exact-case match — that
run's dump already showed the app itself working, query typed
(51653260160; PR #30775); a "Pixel Launcher isn't responding"
system dialog captured instead of the app under emulator load
(51654409693; driver now waits out ANR dialogs, PR #30783).
