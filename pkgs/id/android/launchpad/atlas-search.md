# Signed-in Atlas search on Android

Android releases default to Atlas disabled. The release workflow reads the
non-secret repository variable `LAUNCHPAD_ATLAS_SEARCH_ENABLED`. Only the
literal value `true` selects the reader. `build-release.sh` always passes an
explicit boolean to Gradle, so legacy settings cannot enable a release.
The APK contains no search door address or credential.

For a direct Gradle build, use `-PlaunchpadAtlasSearchEnabled=true`.
An explicit `false` disables the reader. For compatibility, direct callers
that omit the flag and supply both legacy door properties still select
the reader. The properties only determine whether the reader is enabled.

The reader checks the Launchpad profile on resume and uses the same
first-party session for a JSON POST to `/try/store/api/atlas` with
`Accept: application/vnd.launchpad.atlas+json`. The server selects the
actor from its authenticated session and rejects a different expected
`launchpad_user` before sending the query. Only a verified upstream scope
echo and sanitized `atlas-live` results are accepted. Ordinary Store clients
keep their flat response. An older proxy without the scoped response,
a missing echo, or an unavailable search service cannot trigger a direct
request to the door.

The reader verifies the profile again after a response and checks that
the session is still current when the UI receives it. Pausing clears the
query and results and drops pending callbacks. A failed profile check
offers a retry. Enabling the reader does not provision the server or
retire credentials in older builds. Before real-user rollout, retire any
previous app-scoped door credential and keep its replacement on the
Launchpad server. The old APK build-secret instructions no longer apply.

## Implemented constants & build wiring

Verified against the Android Launchpad sources and release script:

- **HTTP client bounds ([`AtlasSearch.java`](src/main/java/today/developing/id/launchpad/AtlasSearch.java)):** Targets `PATH = "/try/store/api/atlas"` with `Accept: application/vnd.launchpad.atlas+json`, `MAX_RESPONSE_BYTES = 262144` (256 KiB), `CONNECT_TIMEOUT_MS = 5000` (5 s), `READ_TIMEOUT_MS = 30000` (30 s), and `PER_SOURCE = 8`. Surface messaging lives in [`AtlasSearchScreen.java`](src/main/java/today/developing/id/launchpad/AtlasSearchScreen.java) and [`AtlasSearchActivity.java`](src/main/java/today/developing/id/launchpad/AtlasSearchActivity.java).
- **Release script guard ([`build-release.sh`](build-release.sh)):** Explicitly unsets `LAUNCHPAD_ATLAS_DOOR_TOKEN`, `LAUNCHPAD_ATLAS_DOOR_URL`, `ORG_GRADLE_PROJECT_launchpadAtlasDoorToken`, and `ORG_GRADLE_PROJECT_launchpadAtlasDoorUrl`, then invokes Gradle `8.11.1` with `-PlaunchpadUnsignedInputs=true "-PlaunchpadAtlasSearchEnabled=$atlas_search_enabled"` across `:launchpad:verifyPrivateOfflineModules`, `:launchpad:testReleaseUnitTest`, and `:launchpad:testDebugUnitTest`.
- **Gradle build config ([`build.gradle.kts`](build.gradle.kts)):** Exposes `BuildConfig.ATLAS_SEARCH_ENABLED` (`boolean`); the legacy compatibility fallback activates only when `launchpadAtlasSearchEnabled` is omitted and both `launchpadAtlasDoorUrl` and `launchpadAtlasDoorToken` are non-empty.

## Nightly Android verification

Atlas search unit suites (`AtlasSearch*Test`, `AtlasSearchScreen*Test`, `AtlasSearchSessionTest`) run nightly via [`.github/workflows/id-launchpad-android-tests.yml`](../../../../.github/workflows/id-launchpad-android-tests.yml) (daily at `07:29 UTC` / `cron: "29 7 * * *"` and manual `workflow_dispatch`, `30 min` timeout, no `pull_request` trigger per [`.github/ci-policy.md`](../../../../.github/ci-policy.md)), indexed under Surface 4 of [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md).
