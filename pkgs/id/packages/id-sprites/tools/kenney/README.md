# Bring Kenney packs into ID

The [Tiny Town sample](tiny-town/README.md) contains 132 ready-to-draw 16 × 16
tiles. For other packs, start with [Kenney's catalog](https://kenney.nl/assets).
The offline index includes titles, slugs, categories, tags and page links from
two [pinned metadata snapshots](catalog.json). Of the 221 entries, 205 appear
in the newer snapshot. The other 16 carry `legacy: true` and may require an
older local copy. Website availability and pack revisions can change.

## Search and import

Run these commands from this directory with Python 3.10 or later. All Python
dependencies are in the standard library.

```sh
python3 packs.py list town
python3 packs.py discover /tmp/kenney-live.json
python3 packs.py list --catalog /tmp/kenney-live.json
python3 packs.py fetch tiny-town /tmp/my-town
```

`discover` follows the public listing's page links, pausing one second per page,
and writes a new index of titles and URLs. `fetch` accepts new slugs outside the
snapshot. It requires a CC0 indication and one official ZIP on the pack page.
When a site limits downloads or changes its markup, download the desired
archive from Kenney and import it locally. Each command writes a new directory.
The following example uses the exact [Tiny Town 1.1 archive](tiny-town/README.md).

```sh
python3 packs.py import tiny-town tiny-town.zip /tmp/town-v1 \
  --sha256 9768692dccff1d706408a5aedd6ca4f6cd1409506cbc84cb2f862919764be977
```

Both commands accept an optional ZIP SHA-256 pin. Imports record the actual ZIP
digest, preserve its included license file, and publish only after scanning the
whole archive. Local ZIPs carry no automatic license assertion. Check the
license that accompanies each pack before sharing it.

## Read a manifest

`manifest.json` has `pack` provenance, `warnings` for skipped descriptors, and
an `assets` array. Look up `kenney/tiny-town/tiles/tile_0000.png` by `name`.
Resolve its `path` relative to the directory containing the manifest. Check the
file bytes against `sha256` (64 lowercase hex characters). Equal bytes of the
same format share a blob. The original archive path is in `source`. Names use
lowercase ASCII paths, with runs of unsupported characters replaced by a dash.

The CLI indexes all files including models, audio, fonts, vectors and metadata.
Non-image and non-audio blobs use a neutral `.bin` extension. Consumers can
resolve a model's related textures against `source` and choose a suitable
decoder. The sprite renderer only needs supported raster images.

PNG assets include `width` and `height`. The importer reads unrotated
TextureAtlas XML, single-sheet Tiled TSX and matching Kenney Tilesheet.txt
grids. For other PNG sheets, specify the original path, tile dimensions,
spacing and margin. Repeat `--grid` for multiple sheets.

```sh
python3 packs.py import tiny-town tiny-town.zip /tmp/sliced \
  --grid Tilemap/tilemap_packed.png=16,16 --grid Tilemap/tilemap.png=16,16,1,0
```

Each attached region has `{name,x,y,w,h}` in pixels from the top left.
Grid names are zero-based strings in row-major order. The optional `grid`
record carries `tileWidth`, `tileHeight`, `columns`, `rows`, `spacing`, `margin`.

## Browser ZIP picker

A modern browser with Web Crypto and raw deflate support can import local
packs without uploading files. Pass a file selected by the user.

```js
import { openPack } from "./import-zip.mjs";

const pack = await openPack(file, "tiny-town");
const tile = pack.assets.find((a) => a.name === "kenney/tiny-town/tiles/tile_0000.png");
if (tile) {
  const image = await createImageBitmap(new Blob([await pack.read(tile.path)]));
  ctx.drawImage(image, 0, 0);
  image.close();
}
```

The browser reader returns PNG, JPEG, GIF and WebP entries plus matching
Tilesheet.txt regions. Use the CLI for XML and TSX metadata. The browser
validates each raster's ZIP headers, CRC and inflated size, retaining the
archive for later reads. `read` accepts only paths issued by that pack.

Both readers reject path traversal, duplicate normalized names, special files,
encrypted members, ZIPs over 256 MiB, and more than 20,000 members. The CLI
bounds uncompressed members to 128 MiB each and 1 GiB total. The browser
supports standard single-volume ZIPs with UTF-8 or ASCII names and stored or
deflated images, up to 32 MiB per image and 512 MiB total raster and tile
metadata. Large collections can be imported one pack at a time.

## Offline verification

Run on a Fleet runner with Python 3.10+ and Node 24+.

```sh
python3 -m unittest discover -s .
node --test test-import-zip.mjs
```
