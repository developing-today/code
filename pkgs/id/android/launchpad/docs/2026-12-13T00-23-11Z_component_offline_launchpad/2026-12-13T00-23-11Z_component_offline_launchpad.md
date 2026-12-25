# Opening packaged Android apps

The Android WebView starts the same JavaScript module graph as the web player.
The browser has access to an extra target-selection module outside the player
directory and several app stylesheets that the APK cannot resolve. Missing
static imports leave the entire player at its loading message.

Include the shared module from this revision alongside the existing staged
player. Serve it at exactly its relative URL, as a subresource only. Keep
top-level navigation limited to installed apps. Match the actual stylesheet
paths, suppress controls that require online APIs, and give missing dependencies
an actionable failure screen. Preserve the separate catalog-only build.

Verified when the Android unit suite traverses the staged HTML, CSS and static
module references using WebView routing, the generated assets satisfy all the
references, and negative cases still deny unexpected routes. The device check
is an airplane-mode launch, board switch and save/restore, including a
configuration change and a return to the directory.

---

## 2026-12-13T00-34-10Z Update: Incoming public graph links

The native graph shares canonical public thread and collection links. Accept
these through Android Share as read-only graph destinations. A shared link
may select a public object on the known host, never an arbitrary endpoint,
a browser action, an account or a file download. Preserve room and object
identity when following the link or rotating the screen. Use the public
graph API for metadata and render it in the native screen. Keep the file
actions that require a browser out of the offline notebook.

Verified when graph-generated links round-trip to the same ID and API
request, malformed or redirected links cannot select an object, and a
room post or collection opens from Android Share without an account.
