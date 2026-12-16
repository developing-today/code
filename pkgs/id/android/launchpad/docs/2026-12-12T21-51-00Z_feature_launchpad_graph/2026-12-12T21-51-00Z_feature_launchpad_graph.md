# Exploring ID on Android

The Launchpad Android app should make it possible to follow a release to its
platforms, requirements, publisher and public discussions, or inspect a public
collection without downloading its files. The graph is a native Android screen.
The existing store and discussion pages remain responsible for signed actions.

Use the guest catalog as an offline starting point. Keep the display projection
in memory, distinguish publisher IDs from listing IDs, and join references to
real platform listings only where the host name matches. Follow public rooms and
thread cursors on demand. Never load publisher-provided URLs or file payloads.
Fetch collection metadata only from the public graph API, which verifies its
canonical pack before responding. Android shows a read-only preview and does
not independently authenticate or import descriptors.

Give every visible relationship a labelled button. Provide text search, Back,
a full list for large fan-outs, and a share sheet with canonical public links.
Do not share search text, browser sessions, local drafts or app state.

Verified when the JVM tests confirm catalog traversal, directionality,
namespace separation, paging and bounded graph-pack parsing. On a device, open
an app graph, follow its platform to a sibling, go Back, and open a room or
collection. Verify the selected relationship and destination against the web
listing and confirm that the Android share sheet offers only the public URL.
