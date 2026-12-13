# ID Launchpad for Android

The native directory and graph live in the lightweight `:launchpad` module. The
existing `:app` project remains the separate Iroh remote-drive proof of concept.

## Launchpad

Use Android SDK 35, JDK 17 and Gradle 8.11.1 in this directory. Building just
Launchpad requires no Rust toolchain, emulator or Android NDK.

```sh
gradle :launchpad:testDebugUnitTest :launchpad:assembleDebug
```

For the full offline edition, run `bash build-starter.sh` inside the
`pkgs/id-explorer` build environment first. The Android asset task includes
`pkgs/id-explorer/built/try/player` automatically. In Fleet, restore this
directory from the same revision's web build before invoking Gradle.
The module reads the generated catalog and only enables offline playback
when both a catalog entry and its compiled module are present. Without
that directory the smaller APK still opens online editions.

Install `launchpad/build/outputs/apk/debug/launchpad-debug.apk` on Android
8.0 or later. Open **ID Launchpad** and choose an app. The catalog starts
with the same generated Roc inventory as Explorer, then refreshes the
guest catalog from the public Launchpad. Refresh adds platforms, downloads
and publisher releases. Its last public snapshot remains available offline.

- Search across titles, publisher IDs, platforms and capability names. Use
  **Graph** for related apps, **Share** to send a link through Android, or
  share a Launchpad listing to this app to open it without executing it.
- **Launch** opens the bundled edition in your browser. **View in store**
  lets you review publisher content, external destinations and shards first.
  **ID** opens account management in the same browser. Use **Store** to
  publish, save to your library or update a release.
- Browser sign-in is shared across online apps, Forum and Chat in the same
  browser profile. Android keeps no copy of the browser's credentials.
  Opening apps in another browser or a private tab may require signing in.
- When the APK includes a staged web player and matching Roc module,
  **Play offline** runs the local edition. No account or network is needed.
  This local player has a separate storage area from the browser.

Choose **Play offline** on Notebook to work without a browser. Use **Open
.ipynb** or **Export source** to exchange files through the system picker.
The **Browser** button opens the corresponding online app. It leaves the
local editor on the device. Back returns to the previous local app and
prompts before leaving an unsaved notebook.

### Installing two debug builds on one phone

Android checks the signing key on updates. A new CI runner can use a
different debug key. To keep the installed app and its data, choose a
separate package name when building the new debug APK.

```sh
gradle -PlaunchpadDebugSlot=notebook :launchpad:testDebugUnitTest :launchpad:assembleDebug
```

This produces **ID Launchpad (notebook)** in the normal debug output
directory. The package ID ends in `.slot.notebook`. Pick a new slot for
each additional independent install. Use 1–16 lowercase letters or digits,
starting with a letter. Builds without this option and release APKs retain
the original application ID and label. Each install has separate local
saves. Export files from the old install before removing it.

Manual checks should include a cold start in airplane mode, launch and
rotation of an offline game, a refresh on Wi-Fi, a shared Chat or Forum
room, a graph-to-app round trip and returning from browser sign-in. Verify
the browser retains the same publisher ID when opening a different app.

## Android remote-drive PoC (#1831)

### What this slice does

- `app/`: a foreground Android shell that accepts an Iroh host address, an
  optional world name, and a join capability; it joins the existing
  `/id-world/1` session and displays validated host views.
- `pkgs/id/crates/id-android-remote`: a small Rust JNI bridge. It reuses the
  shell contract and `WorldClient`, keeps the transport endpoint in a Rust
  runtime thread, exposes explicit connection errors, and never starts a host
  or listener.
- The capability is used for the join only, is not logged or persisted, and
  the UI field does not save its contents. The APK requests only Android's
  normal `INTERNET` permission; it does not request `VpnService`.
- `check-android-shell.sh`: SDK-free structural check for manifest permission
  shape, JNI wiring, and explicit disconnected/error states.

Tap/drag/scroll relay, cell mapping, ID-record storage/serving, and live-screen
click-through remain later work on #1831. The presence of a connected view does
not claim that input relay works.

### Build

The Gradle `preBuild` task cross-compiles the Rust library for emulator and
device ABIs into `app/src/main/jniLibs`. Install the Rust toolchain from
`pkgs/id/rust-toolchain.toml`, `cargo-ndk` 4.1.2, Android SDK 35, and an Android
NDK r27+; then run from this directory:

```sh
gradle :app:assembleDebug
bash check-android-shell.sh
```

Fleet CI uses the `ghcr.io/cirruslabs/android-sdk:35-ndk` image and installs
the pinned Rust toolchain plus `cargo-ndk` before building. The debug APK is
`app/build/outputs/apk/debug/app-debug.apk`.

### Runtime inputs

- **Host address:** an Iroh endpoint ID, `node-id@ip:port` for a direct socket,
  or a serialized Iroh `EndpointAddr` for other direct transport addresses.
- **World:** optional world name; blank uses the host default.
- **Join capability:** supplied by the operator for this session; it is not
  saved by the app.

The view is the host's latest validated text projection. The native session
continues while the activity is open and stops when the user disconnects or
leaves the activity.
