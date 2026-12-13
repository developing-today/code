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
