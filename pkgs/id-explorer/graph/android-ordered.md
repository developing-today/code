# Ordered reads in the installed Android player

The APK's offline WebView serves a fixed set of static resources at
`https://appassets.androidplatform.net`. The trusted player dispatches
`graph.get` only for an app with the matching catalog permission. It
uses the [ordered reader](ordered-reads.md) over this origin's IndexedDB
with an empty upstream list. A missing or damaged answer is unavailable.
The offline player cannot certify absence or resolve mutable names by
itself. It accepts verified immutable references from the anonymous public
partition, up to the 44 KiB scalar limit. Only trusted host code may
populate that cache. No public pack import screen or automatic preload is
enabled here. Account-specific data requires a separately authorized store.
There is no network fallback, JavaScript interface or guest-selected route.

## Private Fleet exercise

Use a clean, disposable checkout with the Explorer dependencies, Chromium,
JDK 17 and the project's Android build tools. Stage the fixture only into
a new directory in that checkout. It uses a test catalog with one synthetic
ABI guest. The APK excludes guest Wasm. The JVM test installs the exact
module through `OfflineBundleStore` with the digest in the test catalog.

From `pkgs/id-explorer` in Fleet, run these commands.

```sh
mkdir -p built/try
node test/ordered-read-android.mjs --stage built/try/player
(
  cd ../id/android
  gradle --no-daemon --max-workers=2 -PlaunchpadUnsignedInputs=true \
    :launchpad:assembleDebug
)
node test/ordered-read-android.mjs --apk ../id/android/launchpad/build/outputs/apk/debug/launchpad-debug-unsigned.apk
```

When the Java fixture repairs in #34443 are present, also run
`gradle --no-daemon --max-workers=2 -PlaunchpadUnsignedInputs=true :launchpad:testDebugUnitTest`
in `pkgs/id/android`. The import walker in `OfflineBundleTest` needs the
staged player to inspect the rendered shell.

The exercise uses the Android Java asset resolver and app-private module
store, then runs the shipped HTML, player and guest under Chromium. Every
phase reopens a temporary Chromium profile in a new process. The test
confirms that activity resumes, then selects **Start over** to force a
fresh request without erasing the graph cache. The shared probe checks joined reads, authority,
disconnection, repair and retraction using synthetic peers. Independently,
the player must send the actual ABI guest a canonical graph result that
produces the same recorded state as a direct run of that event. The first
open expects an unavailable answer and subsequent opens reuse public bytes.
No fixture peer is available to the player. The test separately extracts a
synthetic public pack and checks descriptor and hash reads, rejection of
corrupt and oversized objects, and behavior after removal.

For diagnostics, `--assets DIR` takes the generated Android asset directory
instead of a packaged APK. Report that result separately. Neither mode
runs Android System WebView on a device or signs an APK.
