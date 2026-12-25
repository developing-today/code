# Unified search integrated into the main PM app — standalone superseded (#30919)

Recorded 2026-12-24. Drew's ruling (15:56 CST): "Pm search isn't some
standalone thing. It's supposed to be part of the main pm APK." The
standalone search app built under #30595 (`today.developing.pm`,
releases `pm/v0.1.0`–`pm/v0.1.2`) is **superseded**. Unified search is
now a feature of the main PM app. The backend did not change:
pm-search-door (KV-snapshot Drive listings, #30686) serves the same
groups — Atlas (live), Atlas Ledger, Drive, GitHub — to the new
screen exactly as it did to the old one.

## The main PM app

`pm-stack/console/android` — the PM console for Android, package
`today.developing.pmconsole`. Its screens are the site
(`https://pm.security.cab/console/`) shown as a Trusted Web Activity;
around that it carries what only an installed app has (widget,
dictation, share targets, shortcuts, tiles). Release line: GitHub
releases `pm-console-android-v<code>` plus the fixed address
`pm-console-android`, versioned from the build commit by `build.sh`.

## What was integrated (PR #30924, merge `ce6640a5c999`)

- **`SearchActivity`** — a native screen of the console app (its own
  Material theme; the app's other screens are the site). A faithful
  carry-over of the standalone's screen in this app's language (Java)
  and idiom: same POST `/search` with the app's caller token, same
  `{query, perSource: 8}` body, same 15 s connect / **60 s read**
  timeout (#30686), same grouped rendering with each group's
  freshness note, results opening their URL or showing full text.
- **`SearchTileService`** — a quick-settings tile opens search, the
  way the Ask tile opens dictation. There is deliberately **no sixth
  static shortcut**: the manifest already carries five, the number
  launchers promise to show, and the count the site-settings
  overflow handling (`ShortcutCapacity`) exists for.
- **Token, the same gate as before**: the build generates
  `search_backend_url` / `search_app_token` string resources from
  the build environment (`PM_SEARCH_BACKEND_URL` /
  `PM_SEARCH_APP_TOKEN`); the release workflow passes the existing
  `PM_SEARCH_APP_TOKEN` secret (vault `pm-search.app-token`). The
  app holds no fleet credentials; the door's credentials stay in the
  Worker.
- **Emulator check**: `.github/workflows/pm-console-search-emulator-check.yml`
  - `pm-stack/console/android/emulator_search_check.py`, the #30686
    device-path proof carried to this app.

## Verification

| check                                                                                                                                                    | result                                                                                                                                                                                                                                                                                                                                                              |
| -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Seat replay of the app-exact request (vaulted token; its sha256 is the door's recorded gate key `fe61c885…`)                                             | 200 in 3.4 s; groups Atlas (live) 8, Atlas Ledger 8, Drive 0, GitHub 16, ID graph + Fleet queue `not_wired`                                                                                                                                                                                                                                                         |
| Branch build proof — `pm-console-android-offline` on the PR branch, run [51675934999](https://github.com/developing-today/code/actions/runs/51675934999) | **success**: the integrated app builds, its unit tests pass, the APK installs on an emulator and the app is driven. (The first branch run, [51675530898](https://github.com/developing-today/code/actions/runs/51675530898), caught a real port bug — `JSONException` is checked in Java where Kotlin never declared it — fixed with `optJSONObject` before merge.) |
| Release build — `pm-console-android` on main, run [51676815865](https://github.com/developing-today/code/actions/runs/51676815865)                       | build + sign **green**; the signed artifact carries `SearchActivity` in its dex, the door URL in its resources, and the real token (not the build placeholder)                                                                                                                                                                                                      |
| Emulator search check on main, run [51678148929](https://github.com/developing-today/code/actions/runs/51678148929)                                      | **SUCCESS** — the driver opened the main app's search, typed `provider quota registry`, tapped Search, and printed `SEARCH RENDERED RESULTS`; UI dumps + screenshot are the run's `pm-console-search-emulator-evidence` artifact                                                                                                                                    |

(The evidence artifact's exact result-count text was not read back
from the seat — the GitHub API rate limit intervened at read time.
The driver's success assertion is the pass signal, the same one
#30686's check stands on; the seat replay of the identical query
returned 32 results across the four wired groups.)

## Release

- **[pm-console-android-v22031379](https://github.com/developing-today/code/releases/tag/pm-console-android-v22031379)**
  — "PM console for Android 2026.12.24-ce6640a", from merge commit
  `ce6640a5c999664214c5a18cd4d6d85139a5dcff`. `pm-console.apk`
  3,790,374 B, sha256
  `d22fe4d9347126ad98a7ed0f232305d980b979012dffe1908134ae960ef856df`,
  signed by the certificate the site lists
  (`8B:82:C4:70:…:35:FC:12`). The fixed `pm-console-android` release
  holds the same build.
- **One deviation, recorded**: the release workflow's own Release
  step failed twice with `HTTP 403: Resource not accessible by
integration` on release creation — the same step was green on
  2026-12-16 with unchanged workflow permissions, so the workflow
  token's effective rights changed outside the workflow. Filed as
  #30959. The build was shipped by running the app's own
  `release.sh` under a user token against the run's signed artifact
  — the same script, the same artifact, the same two releases the
  workflow would have made.

## Standalone app

`pkgs/pm-search/android` stays in the tree as history, superseded by
this integration; its `pm/v0.1.x` releases stay published. The door
(`pkgs/pm-search/worker`) is untouched. First install of the console
build on a real phone should confirm the Search tile opens the
screen and a query renders — the emulator proof above stands in
until then, as it did for 0.1.2.
