# Release ID Launchpad

Change both values in [release.properties](release.properties) in the release PR. Use a higher Android version code and a higher three-part version. Merge to main. The [deploy workflow](../../../../.github/workflows/id-explorer-deploy.yml) builds the browser catalog once, deploys the public Launchpad and Explorer Workers, and packages the same apps for Android. Normal web changes continue to deploy independently of an Android version bump.

Publishing a stable GitHub release named `id-launchpad-vX.Y.Z` on a merged commit with matching properties also starts the workflow. Leave room for the generated files. The publisher never replaces numbered files. Releases for other products, prereleases, unrelated tags and already packaged releases are ignored.

[Atlas search](atlas-search.md) defaults to enabled. The release build reads only
the non-secret `LAUNCHPAD_ATLAS_SEARCH_ENABLED` switch (unset defaults to
`true`; set it to `false` to disable). Keep search door
credentials on the server.

## Where updates land

- [Android updates](https://github.com/developing-today/code/releases/tag/id-launchpad-android) links to the current signed APK. The fixed address for [latest.json](https://github.com/developing-today/code/releases/download/id-launchpad-android/latest.json) serves `schema` (`1`), `package` (`today.developing.id.launchpad`), `versionCode`, `versionName`, `commit` (40-hex), and the signed APK's `sha256` digest (64-hex) and `size` in bytes. Before clobbering `latest.json`, `publish.py` writes the prior channel manifest to `previous.json` as an interrupted-update fallback.
- Each numbered release (`--latest=false`) contains four assets: `ID-Launchpad-<versionName>.apk` (up to 128 MiB), `ID-Launchpad-web-<versionName>.tar.gz` (tested browser assets, up to 256 MiB), `SHA256SUMS` (covering the signed APK, web tarball, and `latest.json`), and `latest.json`. The tarball contains public client files. Online services still require the Workers.
- The launcher checks when opened, at most daily after success, with an hour between automatic retries. Under **Updates**, disable daily checks or check immediately. Tap **Download**, then **Install**, and approve the Android prompt. Android may ask you to allow installs from Launchpad first. The installer preserves the existing application's data.
- Versions before 0.7.0 need one manual install of the signed release to gain the updater. Debug and slot apps stay separate.

## Signing and publishing

Signing runs in GitHub Actions. The android job produces an unsigned input artifact; the workflow's `android-publish` job then fetches the four `android-signing.{key-alias,keystore-base64,keystore-password,key-password}` entries from the Fleet Secrets Door over OIDC (the grant in `pkgs/fleet/hosted-worker/src/secrets-door.ts`, fetched by `fetch_signing_secrets.py`), holds them only in a 0700 runner temp dir that is shredded after the job, and runs `publish.py --actions-run … --sha …`. The key is never staged as a GitHub secret. `sign-apk.sh` signs with APK Signature Scheme v2 and v3 only (v1/v4 disabled) and verifies the single-signer `openchamber` SHA-1 fingerprint `aff403ebe31a9f6955fbaeee8511e2921923d8fb` before anything is uploaded. The release contract is unchanged: numbered release with the four assets, channel `latest.json` with the `previous.json` fallback, and the publisher never replaces numbered files.

The four entries must exist in the Secrets Door store, not only in the vault: the door sync does not mirror the whole vault, and a missing entry fails the publish job closed (`Secrets Door has no android-signing.…`). They were synced on 2026-12-31; after any key rotation, re-sync the rotated entries through `POST /v1/secrets/sync` with the door token before the next release. The publish job pins Android build-tools 35.0.0, the laptop signer's version — apksigner 37 changed its verify output and the fingerprint check fails closed on it.

The door grant pins `refs/heads/main`, so only push and workflow_dispatch runs sign in Actions. A manually created numbered release (release event, tag ref) skips the publish job and falls back to the laptop signer below. If the channel already serves the version being published — for example the fallback got there first — the publish job is a verified no-op rather than a re-sign.

### Laptop signer (fallback only)

One Fleet host with the shared Android key, authenticated GitHub CLI, JDK and SDK build tools can still verify a finished workflow and publish the signed release. In this directory on amd, run `ANDROID_BUILD_TOOLS=/absolute/path/to/build-tools/35.0.0 bash install-signer.sh` (with no positional arguments) once and again after reviewing changes to the signing scripts or service. The installer verifies executable `aapt`, `zipalign`, and `apksigner` under `ANDROID_BUILD_TOOLS` (plus `systemctl`, and `nix-store` when pinning a `/nix/store` build-tools root), installs `publish.py`, `sign-apk.sh`, and the `build-tools` symlink into `$HOME/.local/share/id-launchpad-signer`, and installs the systemd user units into `$HOME/.config/systemd/user`. The user service uses its installed copy and ignores scripts in build outputs. On the laptop, `sign-apk.sh` reads the same four entries through `fleet secrets get`.

The timer checks every five minutes, processing one pending artifact newest-first per run and tracking receipts in `~/.local/state/id-launchpad/published`. **Stop the timer** (`systemctl --user stop id-launchpad-release.timer`) now that Actions is primary: left running it is harmless in the steady state — once the channel serves a version, its monotonic-channel check makes every later artifact a no-op and the numbered release is append-only — but it can race an in-flight Actions publish of the same version, and the loser then fails closed on a digest mismatch instead of clobbering. Start it again only to cover a release event or an Actions outage. Check `journalctl --user -u id-launchpad-release.service` for publication errors. To retry immediately, run `systemctl --user start id-launchpad-release.service`. After the 14-day artifact retention window, run **id-explorer deploy** on main again.

The repo-shipped user units ([`id-launchpad-release.timer`](id-launchpad-release.timer) and [`id-launchpad-release.service`](id-launchpad-release.service)) are cataloged in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) (Surface 2b): `OnActiveSec=1min`, `OnUnitActiveSec=5min`, `AccuracySec=15s`, `Type=oneshot`, `After=network-online.target`, `UMask=0077`, and `TimeoutStartSec=900`. Nightly Android verification runs via [`.github/workflows/id-launchpad-android-tests.yml`](../../../../.github/workflows/id-launchpad-android-tests.yml) (Surface 4 in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md): daily `07:29 UTC` / `cron: "29 7 * * *"` and manual `workflow_dispatch`, `30 min` timeout, no `pull_request` triggers per [`.github/ci-policy.md`](../../../../.github/ci-policy.md)).

If an APK has already shipped, fix forward with a higher code and version. Android will reject a different application ID or certificate and the launcher rejects a downgrade.

## Retrying Android after web publication

If only Android failed on the original main push, merge the Android fix first. In **id-explorer deploy**, select main and enter the original numeric run ID under **recover_android_run** before its browser artifact expires. Leave that field empty for a normal deployment.

The retry checks that the same web revision is still live, the browser artifact belongs to that run and matches its digest, and the fixed revision descends from it. It records the two revisions in the run summary. It runs the usual Android tests, byte comparisons, version check and signing handoff. It cannot change the live Workers. If the site has already advanced or the artifact expired, use the normal build.

## Host ABI & Platform Contract

The browser catalog packaged into both Launchpad web deployments and Android release tarballs runs Roc guests against the living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
