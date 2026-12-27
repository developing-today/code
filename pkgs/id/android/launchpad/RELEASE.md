# Release ID Launchpad

Change both values in [release.properties](release.properties) in the release PR. Use a higher Android version code and a higher three-part version. Merge to main. The [deploy workflow](../../../../.github/workflows/id-explorer-deploy.yml) builds the browser catalog once, deploys the public Launchpad and Explorer Workers, and packages the same apps for Android. Normal web changes continue to deploy independently of an Android version bump.

Publishing a stable GitHub release named `id-launchpad-vX.Y.Z` on a merged commit with matching properties also starts the workflow. Leave room for the generated files. The publisher never replaces numbered files. Releases for other products, prereleases, unrelated tags and already packaged releases are ignored.

## Where updates land

- [Android updates](https://github.com/developing-today/code/releases/tag/id-launchpad-android) links to the current signed APK. The fixed address for [latest.json](https://github.com/developing-today/code/releases/download/id-launchpad-android/latest.json) serves a version, package, source commit, SHA-256 digest and file size.
- Each numbered release contains one signed APK, a tarball of the tested browser assets, SHA256SUMS and the corresponding metadata. The tarball contains public client files. Online services still require the Workers.
- The launcher checks when opened, at most daily after success, with an hour between automatic retries. Under **Updates**, disable daily checks or check immediately. Tap **Download**, then **Install**, and approve the Android prompt. Android may ask you to allow installs from Launchpad first. The installer preserves the existing application's data.
- Versions before 0.7.0 need one manual install of the signed release to gain the updater. Debug and slot apps stay separate.

## Signing host

The Actions job deliberately produces an unsigned input. One Fleet host with the shared Android key, authenticated GitHub CLI, JDK and SDK build tools verifies the finished workflow and publishes the signed release. In this directory on amd, run `ANDROID_BUILD_TOOLS=/absolute/path/to/build-tools/35.0.0 bash install-signer.sh` once and again after reviewing changes to the signing scripts or service. The user service uses its installed copy and ignores scripts in build outputs.

The timer checks every five minutes. Check `journalctl --user -u id-launchpad-release.service` for publication errors. A sleeping signer catches up once awake. To retry immediately, run `systemctl --user start id-launchpad-release.service`. After the 14-day artifact retention window, run **id-explorer deploy** on main again. To pause publication, stop `id-launchpad-release.timer` and wait for any active signing operation to finish.

If an APK has already shipped, fix forward with a higher code and version. Android will reject a different application ID or certificate and the launcher rejects a downgrade.
