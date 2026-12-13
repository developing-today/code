# ID Launchpad for Android

The native directory and graph live in the lightweight `:launchpad` module. The
existing `:app` project remains the separate Iroh remote-drive proof of concept.

## Launchpad

Use Android SDK 35, JDK 17 and Gradle 8.11.1 in this directory. Building just
Launchpad requires no Rust toolchain, emulator or Android NDK.

```sh
gradle :launchpad:testDebugUnitTest :launchpad:assembleRelease
```

For the full offline edition, run `bash build-starter.sh` inside the
`pkgs/id-explorer` build environment first. The Android asset task includes
`pkgs/id-explorer/built/try/player` automatically. In Fleet, restore this
directory from the same revision's web build before invoking Gradle.
The module reads the generated catalog and only enables offline playback
when both a catalog entry and its compiled module are present. Without
that directory the smaller APK still opens online editions.

Install the [signed release](#release-and-preview-installs) on Android
8.0 or later. Open **ID Launchpad** and choose an app. The catalog starts
with the same generated Roc inventory as Explorer, then refreshes the
guest catalog from the public Launchpad. Refresh adds platforms, downloads
and publisher releases. Its last public snapshot remains available offline.

- Search across titles, publisher IDs, platforms and capability names. Use
  **Graph** for related apps, **Share** to send a link through Android, or
  share a Launchpad listing to this app to open it without executing it.
- **Live** opens the hosted edition inside Launchpad. It uses the same
  identity and storage as Sprite Studio. For installed apps, **Offline**
  opens the bundled player without a connection. Its saves stay in that
  player. Public room links always use Live. Publisher downloads and
  external links may use the browser.
- **ID** opens your Launchpad account. To use Google or a passkey, start
  sign-in, remember the six digits, and tap **Continue in browser**.
  Verify your publisher ID and enter the code only in the tab you opened
  from the app. Return to Launchpad. Approvals last three minutes and
  create an independent signed-in app session. No credentials travel in
  the link. Signing out of one session leaves the other signed in.
- **Graph**, **Store**, **Forum** and **Chat** share hosted sessions.
  Public directory and graph requests remain anonymous. **Browser** in
  the live toolbar is optional. Online and installed saves stay separate.

Choose **Offline** on Notebook to work without a browser. Use **Open
.ipynb** or **Export source** to exchange files through the system picker.
The **Browser** button opens the corresponding online app. It leaves the
local editor on the device. Back returns to the previous local app and
prompts before leaving an unsaved notebook.

### Release and preview installs

The distribution package is `org.developingtoday.id.launchpad.app`.
Fleet produces `launchpad/build/outputs/apk/release/launchpad-release-unsigned.apk`.
Sign this file on the signing host using Android SDK `apksigner` and the
existing Launchpad release key. Check the certificate SHA-256 fingerprint
with `apksigner verify --verbose --print-certs ID-Launchpad.apk` before
distribution. An update needs the same signing key and package with an
increased version code. Keep the key and password out of runner caches,
source control and build artifacts.

Older debug previews use different keys and package IDs. **Keep the old
installation and its app data** until you have linked its device ID or
exported your files, then verified your saves in the new installation.
Signing into the browser alone does not transfer a local WebView key.
Offline saves remain with the player that created them.

Developers can isolate a test installation with
`-PlaunchpadDebugSlot=notebook :launchpad:assembleDebug`. The debug package
then ends in `.slot.notebook`. Choose 1–16 lowercase letters or digits
starting with a letter. All variants display **ID Launchpad**. Inspect
the package ID to tell test builds apart. See the
[release identity and save location design](../../../doc/2026-12-13T07-32-29Z_design_launchpad_android_identity/2026-12-13T07-32-29Z_design_launchpad_android_identity.md).

To check a build, start Asteroids with **Offline**, steer, thrust and fire.
Rotate the display. Reconnect, refresh the catalog and open a shared room.
Follow an app to Graph and back, then check the account shown after
browser approval in both the hosted store and a live discussion.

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
