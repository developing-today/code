# Returning to the Android player

An offline session can switch between several apps. Android Back currently
closes the player, activity recreation goes back to the original launch ID,
and opening the current edition online requires exiting and searching again.

Keep a bounded trail of installed IDs, rebuilt from strictly accepted player
pages. Restore only IDs still installed in this APK and always use an offline
entry URL. The trail is activity state. Never store account, room, form data,
private URLs or a WebView snapshot in Android's saved instance state. A local
checkpoint remains the way to restore unsaved work after process death.

Use Back for the previous app and Close for the directory. An explicit
browser action can open the current first-party app without sending the
local seed, progress or credentials. Keep the native player open for return.

Verified when a JVM reference model agrees with navigation, bounded history,
recreation and catalog changes, and every browser handoff contains just the
installed app ID. On Android, switch games, use Back, launch in the browser
and return, then recreate the activity and check the selected app.

---

## 2026-12-13T01-31-11Z Update: Android Notebook files

Only the committed offline Notebook receives a message port. A dedicated
protocol accepts a single pending open or save request. Android asks the
user for a document each time. The system picker owns the location and
the app never returns it to JavaScript. Navigation or teardown closes the
port and invalidates pending replies. Keep generic WebView file and content
access disabled.

Imports accept at most 256 KiB of strict UTF-8 notebook data. The shared
editor validates each cell before replacement. Export only UTF-8 IPYNB,
HTML and Roc files up to 1 MiB. Keep native transfer controls hidden until
the editor has acknowledged the port.

Verified when JVM tests show exact byte limits, valid Unicode round-trips,
safe file names, payload and routing rejection, and successful builds with
and without staged web assets. Device acceptance needs a real document
provider to test cancel, permission loss, import and export.

---

## 2026-12-13T01-43-00Z Update: Preserving pending edits

Before Back, Close or a switch to another local app, query only the
Notebook surface's unsaved flag. Present a native choice when dirty,
unavailable or timed out. An earlier callback must never affect another
page. The navigation trail changes only after the user chooses to leave
or an active surface reports clean.

## Implementation Sync & Scheduled CI

- **Navigation trail (`PlayerHistory` / `PlayerActivity`)**: [`PlayerHistory.java`](../../src/main/java/today/developing/id/launchpad/PlayerHistory.java) caps the bounded trail at `MAX_ENTRIES = 32` (`LIMIT = MAX_ENTRIES`), stored in activity state under `TRAIL = "offlineTrail"` in [`PlayerActivity.java`](../../src/main/java/today/developing/id/launchpad/PlayerActivity.java).
- **Notebook transfer limits (`NotebookDocument` / `NotebookFiles`)**: [`NotebookDocument.java`](../../src/main/java/today/developing/id/launchpad/NotebookDocument.java) enforces `IMPORT_LIMIT = 256 * 1024` (256 KiB), `EXPORT_LIMIT = 1024 * 1024` (1 MiB), and MIME mappings `application/x-ipynb+json` (`.ipynb`), `text/html` (`.html`), and `text/x-roc` (`.roc`); [`NotebookFiles.java`](../../src/main/java/today/developing/id/launchpad/NotebookFiles.java) bounds message payloads at `MAX_MESSAGE_CHARS = 6 * 1024 * 1024 + 2048`.
- **Scheduled CI & governance**: Verified nightly by [`.github/workflows/id-launchpad-android-tests.yml`](../../../../../../.github/workflows/id-launchpad-android-tests.yml) (`29 7 * * *` / daily `07:29 UTC` + `workflow_dispatch`, `30 min` timeout; Surface 4 in [`doc/fleet-schedule-registry.md`](../../../../../../doc/fleet-schedule-registry.md)); flat `r3` patch-series handoff follows [`doc/living/patch-series-exchange.md`](../../../../../../doc/living/patch-series-exchange.md).
