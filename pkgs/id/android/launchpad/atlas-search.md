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
