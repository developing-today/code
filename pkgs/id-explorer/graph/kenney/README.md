# Kenney image lookup

The Launchpad catalog indexes **48,192 PNGs** in 155 named collections, comprising
35,998 2D sprites, 4,686 UI images and 7,508 icons. The [pinned mirror](https://github.com/shorepine/kenney/tree/3694c6879e487c108f55677be7dd2ca75b07cc3b)
identifies the art by [Kenney](https://kenney.nl/assets) as [CC0](https://creativecommons.org/publicdomain/zero/1.0/).
The mirror excludes package previews, vectors and duplicate sheet layouts. The
pack index and ZIP importer cover additional releases and non-raster media.
A pack listing does not guarantee the mirror includes that release.

## Offline staging

Run `bash graph/kenney/stage.sh "$dest"` from `pkgs/id-explorer`, with
`$dest` pointing to the staged `try` folder. The local source metadata in
`tree/` consists of the mirror's original TSV and PNG paths with their Git blob
IDs. Staging checks the uncompressed SHA-256 of each file and rejects name
collisions. It produces a browser catalog and 256 small allowlists for Worker
lookups. No network connection is needed to stage the index or run
`node --test graph/kenney/kenney.test.mjs` on Fleet with Node 24.

To recover the same metadata from the source revision use
`bash graph/kenney/snapshot.sh graph/kenney/tree`. This requires curl,
jq, gzip and sha256sum. The operation checks the pinned digests before replacing
the compressed files. Updating to a new release requires reviewing the source
revision, counts, digests, license and artwork provenance again.

## Runtime

Use `await kenneyCatalog()` on demand. Search the returned rows by name,
title, pack, kind and slot. Use their `src` values to request only visible
previews. The same-origin endpoint checks a static allowlist and the exact size,
Git blob ID, dimensions and format of each PNG. The Worker first requests the original image from GitHub's raw host. If the
connection fails, the host throttles the request or the file is unavailable,
the Worker can fetch the same pinned commit from jsDelivr. Each attempt has
a six-second deadline. Both sources require a direct HTTP 200 and identical
Git blob ID, dimensions and byte length. The browser and Android WebView
continue to load only same-origin thumbnails. A preview never publishes art.

Each Worker isolate can reuse 512 verified PNGs up to a combined 4 MiB.
Failures, unverified bodies and in-flight I/O stay outside that cache.
The static allowlist still applies on every lookup. Run the integration
check from `pkgs/id-explorer` after installing the Worker dependencies and
generating the packaged catalog with `python3 catalog.py --write`.

```sh
node --experimental-transform-types --test graph/kenney/kenney.test.mjs test/sprites-graph.test.mjs
```

The graph host calls `kenneySprite(name,env)` for a first reference. That
function converts authenticated PNG bytes to canonical RGBA colors including
transparency. It handles color palettes, packed grayscale and Adam7 passes.
The editor copy preserves the image's proportions within 512 pixels per edge
and 84,000 pixels total, using nearest-neighbor sampling where necessary.
The PNG endpoint returns the original pixels. The graph stores the resulting
sprite under its own content identity.
