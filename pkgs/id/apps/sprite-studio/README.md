# Sprite Studio

Draw and animate a named sprite in an ID world, a WebAssembly host or a native Linux x64 terminal. All three run the same Roc model. The editable pixels stay local to that model. The only requested host capability is a 50 ms timer while the preview is running.

## First edit

Start the native binary at `stdio/sprite-studio-stdio`. Type each command on its own line.

```text
open hero/scout
dot 3 4 17
dupe
flip
delay 150
play
tick
stop
export
```

This places one pixel on the scout, inserts a mirrored copy of the first frame with a 150 ms duration, and prints a portable patch. The world and web editions advance on host ticks. Use `tick` in stdio to advance by 50 ms. Timing carries fractional frame progress into the next frame.

| Goal | Commands |
| --- | --- |
| Find artwork | `list`, `open hero/scout`, `o` for the next sprite |
| Start fresh | `blank` resets to one transparent frame with the current base. `clear` clears just this frame. |
| Draw | `move X Y`, `w` `a` `s` `d` or arrows, `x` to paint, `e` to erase, `i` to sample. `dot X Y INK` paints directly. |
| Select ink | `ink 0` for transparency, `ink 1` through `ink 32` for colors, `+` and `-` to cycle. `theme` changes the preview palette. |
| Animate | `frame 0`, `[`, `]`, `dupe`, `add` for a transparent frame, `delete`, `flip`, `delay 20` through `delay 10000`, `play`, `stop` |
| Revise | `undo`, `redo` for up to 24 session edits. Moving the cursor and previewing art are free. |
| Exchange | `export` prints a single JSON line on stdio. Use the world or web snapshot for the same JSON. Paste `import ` followed by the JSON on one line. |

All coordinates and frame indices start at zero. The stdio grid uses `@` for the cursor, `.` for transparency, digits for inks 1–9 and letters A–W for inks 10–32. The world and web hosts render colored Screen cells and switch to half blocks on smaller viewports.

## Interoperability

The shared [Roc sprite library](../../packages/id-sprites/) provides the indexed artwork. An IDSP1 patch names the base, pins its SHA-256, and stores the original source frame index, duration and a list of changed pixel pairs per frame. Each pair holds a row-major index and an ink number. Copying a cel retains its original source. Repainting the original color removes that edit at export.

The native editor accepts stock bases up to 24 × 24 pixels, 1–10 frames, 20–10,000 ms durations and the indexed Grove palette. Freeform web colors, mismatched source revisions, duplicate pixels and out-of-range coordinates fail the whole import without changing the current drawing. Keep the frame count, slot and dimensions unchanged when authoring a compatible skin. The host checkpoint includes cursor, ink, playback phase and preview theme. Undo history lasts for the current editing session.

### Use a patch in another Roc app

Add `studio: "../../sprite-studio/core/main.roc"` and `sprites: "../../../packages/id-sprites/package.roc"` to a sibling app's core package, then import `studio.App` and `sprites.Sprites`. The host supplies a string and decides when the player may install a skin. Keep the resolved sprite in the model so rendering does not parse the patch on each tick.

```roc
choose : Sprites.Asset, Str -> Sprites.Asset
choose = |stock, raw| match App.import_asset(raw) {
    Ok(art) => if Sprites.compatible(stock, art) { art } else { stock }
    Err(_) => stock
}
```

The derived asset has no digest until the host hashes its new pixels. Its source digest remains in the original patch.

## Build and verify

Use the pinned ID toolchain on a Fleet runner. From `pkgs/id`, with the shared catalog present, run

```sh
bash apps/sprite-studio/program/build.sh
bash apps/sprite-studio/web/build.sh
bash apps/sprite-studio/stdio/build.sh
node apps/sprite-studio/test-hosts.mjs
```

The host test opens real artwork, checks sparse patches against the browser reader, imports a browser edit, compares native output, rejects invalid patches and checks playback against a separate elapsed-time model.

## Visual editor

The browser companion under `studio/` shares the artwork and IDSP1 model. On Launchpad, the Sprite Studio listing opens the visual editor. The portable file works in a current desktop browser without a server. The ID player route still exposes the Roc WebAssembly build. The companion is written in JavaScript so direct painting, file selection and image decoding need no new privileges in the pure drawing model.

- To draw over a hero, choose one in the library and paint with a stock ink. Preview the result in the forest. Use **Export → Base diff** to save just the timing and changed pixels. Use **Load pilot diff** in Pacifism with an eight-frame hero patch up to 24 KiB.
- To animate a new icon, select **New**, draw, choose **Duplicate**, and turn on **Onion** to see the previous frame. Change each frame's duration, move frames with the arrows, and press **Play**. Use **Save** for a named device copy.
- To replace a sprite, choose a compatible entry under **Live preview** and use **Copy swap into edit**. The selected base stays pinned. A patch captures the difference between the source and the swapped frames.
- To make a tile set, select a terrain or path sprite. **Export → Texture atlas for a game** creates a PNG and matching region map, with NESW neighbor masks and per-frame timing.
- Use **Import** for raster files, JSON, graph proposals or ZIPs. **Open a Kenney ZIP or asset folder** accepts a local pack without executing its contents. For a plain sheet, import the image first, then reopen Import to slice the current sheet into frames. Pick the slot before slicing.
- Select **Kenney packs** for the searchable index. The shipping sample is **Tiny Town**. The full game-asset catalog is available on demand, subject to website availability. Legacy entries may need a saved copy.

Use **Export → Sprite JSON** for standalone data and **Original base** when sharing a patch whose underlying sprite is not installed elsewhere. Keep a downloaded copy when using a temporary browser profile. Direct URL loads require HTTPS and CORS. Reading an ID graph through the browser needs the same-origin ID web API. Use graph proposal import/export for offline exchange.

## Launchpad public gallery

Open **Sprite Studio** in Launchpad or visit `/try/sprites/`. The public gallery works without an account. You can search by exact name, slot, SHA-256 or graph object ID. **Save** keeps a named copy in this browser's IndexedDB. Deleting that copy leaves public versions available.

**Share** previews the actual pixels. Apply any preview effects that should become part of the artwork first. Choose **Publish to public gallery** to put up to 1 MiB of canonical frames on the public ID graph. If prompted, sign in with a Launchpad ID and confirm publication. Send the returned URL to anyone. Opening a link, importing a file and playing a game are read-only actions. No account is needed to download, draw, export, or keep a device copy. A remix keeps its public parent even after saving and reopening the device copy.

Choose **Play in Pacifism** for an eight-frame 24 × 24 hero. To keep a hero private, use **Save** in the editor, then choose **My pilots** in Pacifism on this browser. Pacifism maps custom colors to Grove and imports the smallest compatible skin patch. Very dense edits may exceed its 24 KiB checkpoint budget. The original public image remains unchanged and the game keeps its existing pilot if loading fails.

### Reuse from a Launchpad host

Bundle the graph reader from `pkgs/id-explorer/graph/sprites.mjs` into another same-origin host. Pass only validated graphics into the Roc model. For example, from the graph directory:

```js
import { publicSprites, listSprites } from './sprites.mjs'
import { Library, compatible } from '../../id/packages/id-sprites/web/assets.mjs'

const library = new Library({graph: publicSprites()})
const {items} = await listSprites(null, fetch, {slot: 'hero'})
for (const {id} of items) {
  const candidate = await library.resolve({source: 'graph', key: id})
  if (compatible(library.get('hero/pilot'), candidate)) {
    // Present this choice. Keep its graph ID in the player's settings.
  }
}
```

Use a descriptor ID for permanent references. The same reader accepts a unique exact name or a `sha256:` digest. Names are discovery labels, so a non-unique match fails. The graph stores a public file descriptor with a content-addressed blob, SHA-256 and dimensions, frame count, slot and a `remix-of` edge when applicable. It never stores local file paths, undo stacks or account credentials in a sprite.
