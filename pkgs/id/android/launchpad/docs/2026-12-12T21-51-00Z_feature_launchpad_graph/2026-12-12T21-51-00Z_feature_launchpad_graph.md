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

## Implementation Sync & Scheduled CI

- **Graph projection & pack bounds ([`LaunchGraph.java`](../../src/main/java/today/developing/id/launchpad/LaunchGraph.java))**: Root node `ROOT = "home"`, public API prefix `API = "/try/graph/api?"` (references-only `full=0`), room regex `ROOM = [a-z0-9][a-z0-9_-]{0,47}`, object ID regex `ID = content/raw-blake3-256.[0-9a-f]{64}`, pack headers `id.graph-pack/v1\n` and `id.graph-pack/v2\n`, bounded by `MAX_PACK_BYTES = 8 MiB` (`8 << 20`), `MAX_PACK_OBJECTS = 250`, and `MAX_PAGE_CACHE_BYTES = 2 MiB` (`2 << 20`).
- **Scheduled CI & governance**: Verified nightly by [`.github/workflows/id-launchpad-android-tests.yml`](../../../../../../.github/workflows/id-launchpad-android-tests.yml) (`29 7 * * *` / daily `07:29 UTC` + `workflow_dispatch`, `30 min` timeout; Surface 4 in [`doc/fleet-schedule-registry.md`](../../../../../../doc/fleet-schedule-registry.md)); flat `r3` patch-series handoff follows [`doc/living/patch-series-exchange.md`](../../../../../../doc/living/patch-series-exchange.md).
