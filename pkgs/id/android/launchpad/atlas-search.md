# Signed-in Atlas search on Android

Android releases default to Atlas enabled. The release workflow reads the
non-secret repository variable `LAUNCHPAD_ATLAS_SEARCH_ENABLED` and defaults
to `true` when it is unset; set the variable to `false` to disable the reader
for a release build. Only the literal value `true` reaching
`build-release.sh` selects the reader. `build-release.sh` always passes an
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

## Living Roc Host ABI Cross-Reference

Launchpad Android search surfaces discover worlds and apps backed by `pkgs/id/` runtimes implementing the living Roc host ABI contracts audited at `64f4ac2d7a05`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
