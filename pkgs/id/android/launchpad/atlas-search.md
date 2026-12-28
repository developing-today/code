# Signed-in Atlas search on Android

Atlas is off by default. A private build can select the session reader with
the Gradle property `-PlaunchpadAtlasSearchEnabled=true`. An explicit `false`
disables it even for legacy builds. When the property is absent, builds
that already supply both legacy door properties remain enabled. The APK
receives only a boolean. A new build needs no search door URL or credential.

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
retire credentials in older builds.
