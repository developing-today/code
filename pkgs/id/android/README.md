# ID Launchpad for Android

The native directory and graph live in the lightweight `:launchpad` module. The
existing `:app` project remains the separate Iroh remote-drive proof of concept.

## Launchpad

Use Android SDK 35, JDK 17 and Gradle 8.14.5 in this directory. Building just
Launchpad requires no Rust toolchain, emulator or Android NDK.

```sh
gradle :launchpad:testDebugUnitTest :launchpad:assembleRelease :launchpad:assembleDebug
```

The manual `id-launchpad-atlas-emulator-check.yml` workflow also builds
`:launchpad:assembleReleaseAndroidTest`. It signs both packages with the same
temporary key and opens each of the 25 cartridge routes in the release WebView
on an API 35 emulator. Each route must show its first-use notice and all 22
family credits, draw a frame after stepping, and restore the saved pixels.
The `cabinet-webview.txt` report accompanies the Atlas evidence. This checks
functionality only. Physical device timings follow
[the benchmark procedure](../benchmarks/vm/device/README.md).

For the full offline edition, run `bash build-starter.sh` inside the
`pkgs/id-explorer` build environment first. The Android asset task includes
`pkgs/id-explorer/built/try/player` automatically. In Fleet, restore this
directory from the same revision's web build before invoking Gradle.
The module reads the generated catalog and only enables offline playback
when both a catalog entry and its compiled module are present. Without
that directory the smaller APK still opens online editions.

On Android 8.0 or later, install the [signed APK](https://github.com/developing-today/code/releases/tag/id-launchpad-android).
Developers can [build and sign their own APK](#release-and-preview-installs).

Open **ID Launchpad** and choose an app. The catalog starts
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
- Tap **Sign in** to open the account dialog. For signed-out users Android
  can offer previously authorized Google accounts in a system sheet. Android
  controls the photo and name shown there. Select an account to continue,
  or dismiss the sheet to use **Sign in with Google**, your device ID, or
  Google or a passkey in a browser tab. There is no automatic sign-in.
- To keep access to your device saves from another sign-in, open **Account**
  and select **Link device ID with Google or a passkey** from the primary ID.
  Choose **Continue with Google or a passkey** and enter the app's six digits
  in the browser within three minutes. Review both IDs, verify your browser
  account, then return to the app for **Review link** and **Link these IDs**.
  Both accounts can post and access private libraries and saves as either ID.
  Only link accounts you own. Switching accounts alone leaves saves separate.
- **Graph**, **Store**, **Forums** and **Chat** share the app session.
  **Account** shows the last eight digits of the ID confirmed by Launchpad.
  **Check ID** means the session could not be verified. Public directory
  and graph requests remain anonymous. The graph’s local collection is
  separate from the app account.
- **More → Open in browser** uses a separate browser sign-in. In Offline,
  **App ID** opens account options and **More → Open live in Launchpad**
  opens the same app online. Offline saves remain on this device.
- Tap **Full** to hide the toolbar and system bars. Android Back exits
  full screen before it navigates. **More → View settings** controls
  text size, starting players in full screen and keeping the display
  awake in full screen. These preferences are local to this device.

Choose **Offline** on Notebook to work without a browser. Use **Open
.ipynb** or **Export source** to exchange files through the system picker.
**More → Open in browser** opens the corresponding online app and
leaves the local editor here. Back returns to the previous local app and
prompts before leaving an unsaved notebook.

### Release and preview installs

| Build                                      | Installed application ID                            |
| ------------------------------------------ | --------------------------------------------------- |
| Release                                    | `today.developing.id.launchpad`                     |
| Debug                                      | `today.developing.id.launchpad.debug`               |
| Debug with `-PlaunchpadDebugSlot=notebook` | `today.developing.id.launchpad.debug.slot.notebook` |

Slots take 1–16 lowercase ASCII letters or digits starting with a letter.
All variants display **ID Launchpad**. This is a fresh installation. There
is no migration from previous packages. Android isolates storage by package.

Normal assemble tasks invoke `launchpad/sign-apk.sh` and publish the
verified APKs in `launchpad/build/outputs/signed/`. Use a Linux signing
host with Fleet vault access, the JDK, Android build tools and GNU coreutils.
The signer requires the four `android-signing.*` entries, alias
`openchamber` and certificate SHA-1
`AF:F4:03:EB:E3:1A:9F:69:55:FB:AE:EE:85:11:E2:92:19:23:D8:FB`.
Missing credentials stop signing. The Android debug keystore is disabled.

For remote compilation, pass `-PlaunchpadUnsignedInputs=true` on Fleet.
Only transport the unsigned inputs back to the signing host. Set
`ANDROID_BUILD_TOOLS` to its SDK build-tools directory and use a fresh
output filename. Each call checks the compiled application ID, debug flag,
alignment and single signer. For example, run the following commands from
the Android directory with the downloaded files.

```sh
bash launchpad/sign-apk.sh release launchpad-release-unsigned.apk ID-Launchpad.apk
bash launchpad/sign-apk.sh debug launchpad-debug-unsigned.apk ID-Launchpad-debug.apk
bash launchpad/sign-apk.sh debug.slot.notebook notebook-unsigned.apk ID-Launchpad-notebook.apk
```

Google Credential Manager requests the pinned Web audience. Register
release and debug separately with the shared certificate in Google Cloud.
When Google issues a different authorized presenter (`azp`), the Worker
accepts up to two exact IDs supplied only through the comma-separated
`ID_LAUNCHPAD_GOOGLE_ANDROID_CLIENT_ID` deployment variable. A new slot
is a separate registration and can use the browser approval flow.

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
- The join descriptor (host address, world, and capability) is held in
  memory only for the life of the session—never logged or persisted, and
  the UI field does not save its contents—so a dropped relay stream can
  trigger bounded automatic resume (`RESUME_BACKOFF = [500 ms, 1 s, 2 s]`
  in `pkgs/id/crates/id-android-remote/src/resume.rs`, #26044). During
  reconnect the snapshot reports `"resuming"` while keeping the last
  validated view, returns to `"connected"` with a resumed notice on
  success, and surfaces `"relay dropped and 3 reconnect attempts failed"`
  if the budget is spent; host refusals and contract violations still end
  the session immediately. The rejoin presents the last applied event as
  `after`, with the last view's resume token, so the host replays only what
  the drop missed and the chat panel and an open form carry on (#31398). A
  host that no longer has that history answers with a fresh snapshot, and the
  app starts afresh. The APK requests Android's
  `INTERNET` and `NFC` permissions (`android.hardware.nfc` is optional,
  with an `NDEF_DISCOVERED` filter for `id:` URIs); it does not request
  `VpnService`.
- `check-android-shell.sh`: SDK-free structural check for manifest permission
  shape, JNI wiring, and explicit disconnected/error states.

The shell and `id-android-remote` bridge now implement v1 single-touch, drag,
and release-only fling relay (`nativeTouch`, `nativeFling`) with surface-cell
mapping and producer-side refusal notices for unsupported gestures such as
multitouch, plus `id:` URI NDEF validation (`nativeValidateIdUri`). ID-record
storage/serving and full live-screen click-through remain later work on #1831.

Under the live surface the shell can also type into the app (#29615, #29708):

- **Text field and Send:** sends the text as one `paste` frame (at most 4096
  UTF-8 bytes), then Enter.
- **Key row:** ←, ↑, ↓, →, Backspace, Tab and Esc send the same `input`
  bytes the terminal shells send (`nativeKey`).
- **Paste:** sends the clipboard's text as one `paste` frame.
- **Grid size:** the surface's measured cell grid goes to the host as a
  `resize` frame on connect and on layout changes (`nativeResize`), clamped to
  the contract's 500 × 200.

The frames are built and contract-checked in
`pkgs/id/crates/id-android-remote/src/text_input.rs`. A refused frame shows its
reason as the session notice instead of being dropped.

### Build

The Gradle `preBuild` task cross-compiles the Rust library for emulator and
device ABIs into `app/src/main/jniLibs`. Install the Rust toolchain from
`pkgs/id/rust-toolchain.toml`, `cargo-ndk` 4.1.2, Android SDK 35, and an Android
NDK r27+; then run from this directory:

```sh
gradle :app:assembleDebug
bash check-android-shell.sh
python3 -m unittest discover -s tests
python3 check-16kb-alignment.py app/build/outputs/apk/debug/app-debug.apk
```

The JNI module (`android_jni.rs`) only loads on Android, but
`just test-android-remote` in `pkgs/id` also compiles it on the host with
`--features host-jni-check` (#29689), so a broken JNI signature fails Linux CI
before the APK build.

Android Rust targets (`aarch64-linux-android` and `x86_64-linux-android`)
link with `-Wl,-z,max-page-size=16384` in `pkgs/id/.cargo/config.toml`
(#29451). `check-16kb-alignment.py` is a stdlib-only gate that verifies
every native library has 16 KB-aligned `PT_LOAD` segments and a
`PT_GNU_RELRO` segment, and that stored `.so` entries start on a 16 KB
boundary inside the APK (exiting `1` on check failure, `2` on usage error).

Fleet CI uses the `ghcr.io/cirruslabs/android-sdk:35-ndk` image and installs
the pinned Rust toolchain plus `cargo-ndk` before building. The debug APK is
`app/build/outputs/apk/debug/app-debug.apk`.

### Runtime inputs

- **Host address:** an Iroh endpoint ID, `node-id@ip:port` for a direct socket,
  or a serialized Iroh `EndpointAddr` for other direct transport addresses.
- **World:** optional world name; blank uses the host default. "Find worlds"
  lists the host's public world directory (#32081, `directory.rs`): each world
  with its default mark and whether it is asleep, open or how many are present.
  A tap fills the name. Listing needs no capability and opens no world.
- **Join capability:** supplied by the operator for this session; it is not
  saved by the app.

The view is the host's latest validated text projection. When the view carries
a `screen` surface, its xterm-256 colors and bold are drawn as spans over the
same monospace text, one character per cell (#29663, `styled.rs`).

When the view presents a `form/1` surface, the app shows it above the screen as
native controls (#29878, `form.rs`). Text, number and date fields get boxes,
choices get radio buttons and confirms get a checkbox. A field behind a branch
shows only while its earlier answer matches. Each action gets a button, which
is disabled while an answer waits for the host. An answer is checked against
the form and the shell contract before it is sent, so a malformed one stays on
the phone with its reason. An accepted form closes. A form the host presents
again under a fresh token keeps what was typed.

Under the screen the app shows the world's chat, the last six of up to 50
lines, each named by the participant's display name from the join's snapshot
(or `#id` for someone who joined later), the way the TUI's chatroom names them
(#30232, `chat.rs`). The chat box sends one line as a `chat` frame. An empty,
multi-line or over-2048-byte line stays on the phone with its reason, and a
line the host rate-limits shows as a refusal while the session stays connected.

The Records button lists the world's records, the structured state its program
projects, as `key = value` lines in key order (#30665, `records.rs`). The box
beside it narrows the list to keys that start with a prefix, and More asks for
the next page when the host has one. Values that are not text show as compact
JSON. A failed records fetch shows its reason and the session stays connected,
and so does any refusal the host marks retryable.

The Documents button lists the world's public text documents (`.md`,
`.markdown`, `.txt`) as one button per name, and its own box narrows the list to
names that start with a prefix (#30953, `documents.rs`). Tapping a name opens
the document's text below the list, and More asks for the next page of names. A
missing or unreadable document shows the host's reason, such as "document not
found", and the session stays connected.

The "Let this world nudge me" switch, off for every new session, lets the world
send `client.notify` re-sync hints, the phone's first capability provider
(#31492, `provider.rs`). While it is on, the bridge offers the provider after
each join and answers the host's requests the way the native shell does: a hint
may name a world head and nothing else, at most 30 a minute. An accepted hint
shows as a notice while the app is open. It never becomes a system
notification, a background wake or a push, and turning the switch off withdraws
the offer at once.

The "Let this world read files from a folder I pick" switch, also off for every
new session, opens the system folder picker and then lets the world read files
from that folder with `client.file.read` (#32203, `file_read.rs`). A line under
it says that what the world reads becomes part of its history. The bridge checks
each path as the native shell does (relative, no `..`, no root) and hands the app
its names; the app looks each name up among the picked folder's children, so no
path can leave the folder. A file over 32 KiB, a folder, or a missing file is
refused with the native shell's codes, one read is open at a time, and turning
the switch off withdraws the offer and refuses any read still open. The folder
is kept in memory for the session only.

The bridge joins with `screen_patches`, so after the first full screen the host
can send each change as the cells that changed (#31584). The bridge applies the
patch to the screen it holds, with the same id-core code the host diffs with, and
the app draws the whole screen as before. A patch that does not fit the held
screen is never guessed at: the bridge rejoins and gets a full screen. The join
also offers `screen_msgpack` and `screen_compress` (#32055), so a patch travels
as a binary MessagePack frame, DEFLATE-compressed when that is smaller still,
rather than JSON text. The bridge decodes it with id-core's `screen_codec`, and
a frame that does not decode is handled like a patch that does not fit.

The join also carries the phone's `device_input` (#32177): a keyboard for text,
touch for pointing, any key byte, and no rotary encoder. When a world presents a
form while it handles the phone's input, the host checks the form's fields
against these inputs rather than its own, so a host with no text entry of its own
can still ask the phone for a name or a date.

"Share this world for a day" asks the world for a capability for a friend,
named for them, to watch, to play, or to play and chat (#32141, `share.rs`). The
world mints it from the session's own, so it can do no more, and only a session
that may delegate can share; any other gets a notice and stays joined. The app
opens the Android share sheet with the host, the world and the new capability,
and keeps none of it.

"Put a small file into this world" opens the system file picker and stores the
chosen file, 4 KiB at most, in the joined world's private blob store (#32029,
`blobs.rs`). The bridge sends the file's Iroh content hash with its bytes; the
host checks the hash, applies the world's `blob.put` capability and limits, and
answers with the hash and size it stored, shown under the button. A larger file
is refused on the phone, and a world that does not grant `blob.put` refuses
with a notice while the session goes on.

The native session
continues while the activity is open and stops when the user disconnects or
leaves the activity. Turning the phone, or any other configuration change that
recreates the activity, keeps the session: the new activity takes it up and
redraws from its snapshot, and the nudge switch keeps its setting. So does
the system file picker while it is in front.

## Scheduled release & nightly CI

- **Auto-publish timer (Surface 2b)**: [`pkgs/id/android/launchpad/id-launchpad-release.timer`](launchpad/id-launchpad-release.timer) runs `id-launchpad-release.service` ([`pkgs/id/android/launchpad/publish.py`](launchpad/publish.py)) on a 5-minute cadence (`OnActiveSec=1min`, `OnUnitActiveSec=5min`, `AccuracySec=15s`, `WantedBy=timers.target`); see [`pkgs/id/android/launchpad/RELEASE.md`](launchpad/RELEASE.md) for install and verification details.
- **Nightly Android tests (Surface 4)**: [`.github/workflows/id-launchpad-android-tests.yml`](../../../.github/workflows/id-launchpad-android-tests.yml) runs on a daily `29 7 * * *` (`07:29 UTC`) schedule and manual `workflow_dispatch` (`30 min` timeout on `ubuntu-24.04`, no `push` or `pull_request` trigger; see [`.github/ci-policy.md`](../../../.github/ci-policy.md)).
- **Registry & exchange contract**: Both schedules are tracked in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) (Surfaces 2b and 4); living specification updates follow the flat `r3` layout in [`doc/living/patch-series-exchange.md`](../../../doc/living/patch-series-exchange.md).

## Host ABI & Platform Contract

Offline WebView guests and remote world sessions bridged by Android Launchpad (`:launchpad`) align with the three living Roc host contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../examples/roc-world/ABI.md), [`host.zig`](../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../examples/roc-web-wasm/ABI.md) and [`host.zig`](../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** Distinct 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Delegated share capabilities and `blob.put` admission follow [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
