# APK build record — PM 0.1.0 (#30595)

## Release

- **Release:** [pm-v0.1.0](https://github.com/developing-today/code/releases/tag/pm/v0.1.0)
  (tag `pm/v0.1.0`, published 2026-12-24T18:03:18Z)
- **Assets** (GitHub-reported digests):
  - `PM-0.1.0.apk` — 636,244 B — sha256 `42290d928756fa7169a8701bc4774b09431704a0f680ef1a8b0169e79f843c21`
  - `SHA256SUMS` — 157 B — sha256 `426d3953b1955722a252b92a1562021e3af658a9ad711323670fc3665a7788f7`
  - `latest.json` — 279 B — sha256 `7e32926d3d5e17c55505c6a17e935bff4dd49fc67a0566e343a0dd0f91332a70`
- The tag run's APK is byte-identical to the pre-tag verification
  build's (same digest): the build is reproducible across the two
  runs below.

## Runs (`.github/workflows/pm-search-release.yml`)

| run                                                                              | trigger                         | result                                                                                                                                                             |
| -------------------------------------------------------------------------------- | ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [51637823193](https://github.com/developing-today/code/actions/runs/51637823193) | dispatch on main, publish=false | **failed** at `:app:processReleaseMainManifest` — `src/main` sources missing from the checkout (root `.gitignore` `**/main` rule; fixed by force-add in PR #30625) |
| [51638440292](https://github.com/developing-today/code/actions/runs/51638440292) | dispatch on main, publish=false | **green** — build, sign, verify, artifact (commit `ef652498`)                                                                                                      |
| [51639039063](https://github.com/developing-today/code/actions/runs/51639039063) | tag push `pm/v0.1.0`            | **green** — build, sign, verify, publish                                                                                                                           |

## Signer + badging evidence (from run 51638440292's build record)

`apksigner verify --verbose --print-certs` on the shipped APK:

```
Verifies
Verified using v2 scheme (APK Signature Scheme v2): true
Verified using v3 scheme (APK Signature Scheme v3): true
Number of signers: 1
V3.0 Signer: certificate DN: O=developing.today, CN=PM Search
V3.0 Signer: certificate SHA-256 digest: b7d13e817fe41096e494424af0bb8c2a160a40f499e96b8e7bcd04842d90a1f9
V3.0 Signer: key algorithm: RSA, key size (bits): 2048
```

The certificate digest matches the PM keystore generated for this
app (custody: vault names `pm-search.signing-*`; see
`pkgs/pm-search/android/RELEASE.md`).

`aapt dump badging`:

```
package: name='today.developing.pm' versionCode='1' versionName='0.1.0'
  platformBuildVersionName='15' compileSdkVersion='35'
```

`latest.json` in the release: schema 1, package
`today.developing.pm`, versionCode 1, versionName `0.1.0`, sha256 and
size as above.

## Install/run check — stated honestly

No Android device or emulator route is reachable from this seat
(the laptop channel is down), so **no install or on-device run claim
is made** for v0.1.0. Verification is the signed build plus the
apksigner/aapt inspection above, exactly as the design record's
verification plan allowed. First device install should confirm:
search screen opens, a `provider quota registry` query renders the
Atlas group with its 2026-11-05 snapshot label, and a Drive result
opens its folder in the browser.
