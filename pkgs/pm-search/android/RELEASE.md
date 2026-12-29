# Release PM (Android)

Change both values in [release.properties](release.properties) in the
release PR — a higher Android version code and a higher three-part
version. Merge to main, then dispatch the
[pm-search-release workflow](../../../.github/workflows/pm-search-release.yml)
on main with `publish=true` (tag-push publication is disabled by
`.github/ci-policy.md`; the workflow creates the `pm/v<versionName>`
tag, fleet tag grammar #5790, as part of the release). It
builds the unsigned release APK, signs and verifies it, and publishes
the GitHub release `pm-v<versionName>` with three assets:
`PM-<versionName>.apk`, `SHA256SUMS`, and `latest.json` (schema 1:
package, versionCode, versionName, commit, sha256, size — the
Launchpad's shape).

A manual `workflow_dispatch` with the default `publish=false` builds
and uploads the same files as a workflow artifact without publishing.

## Signing

PM has its **own** keystore (the Launchpad's shared key signs only
the Launchpad package, from its signer host). Custody is in the
vault, by name only:

- `pm-search.signing-keystore` — the PKCS#12 keystore, base64
  (alias `pm`; certificate SHA-256
  `B7:D1:3E:81:7F:E4:10:96:E4:94:42:4A:F0:BB:8C:2A:16:0A:40:F4:99:E9:6B:8E:7B:CD:04:84:2D:90:A1:F9`)
- `pm-search.signing-keystore-password`
- `pm-search.signing-key-password`

The same values are installed as the GitHub Actions secrets
`PM_ANDROID_KEYSTORE_B64`, `PM_ANDROID_KEYSTORE_PASSWORD`, and
`PM_ANDROID_KEY_PASSWORD` for the release workflow. The build also
takes `PM_SEARCH_APP_TOKEN` from Actions secrets (vault name
`pm-search.app-token`) and bakes it into `BuildConfig` — it is the
pm-search-door caller token, not a fleet credential. If the keystore
is ever lost, Android updates break: fix forward with a new package
name, never a new key under the same package.

Migrating PM signing to a signer host alongside the Launchpad's is a
recorded follow-up (#30595), not a release blocker.

## Schedule & CI registry posture

- **Release workflow (manual only, not scheduled):**
  [`.github/workflows/pm-search-release.yml`](../../../.github/workflows/pm-search-release.yml)
  declares `workflow_dispatch` only (`publish` defaults to `false`, `30 min`
  timeout) with no `schedule` or tag-push triggers per
  [`.github/ci-policy.md`](../../../.github/ci-policy.md).
- **Backend schedule registry (Surface 7):** the companion `pm-search-door`
  Worker's `*/10 * * * *` KV snapshot refresh trigger
  ([`../worker/wrangler.toml`](../worker/wrangler.toml), `#30686`) is
  cataloged in
  [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
