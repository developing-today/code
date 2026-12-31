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

| Goal         | Commands                                                                                                                                        |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Find artwork | `list`, `open hero/scout`, `o` for the next sprite                                                                                              |
| Start fresh  | `blank` resets to one transparent frame with the current base. `clear` clears just this frame.                                                  |
| Draw         | `move X Y`, `w` `a` `s` `d` or arrows, `x` to paint, `e` to erase, `i` to sample. `dot X Y INK` paints directly.                                |
| Select ink   | `ink 0` for transparency, `ink 1` through `ink 32` for colors, `+` and `-` to cycle. `theme` changes the preview palette.                       |
| Animate      | `frame 0`, `[`, `]`, `dupe`, `add` for a transparent frame, `delete`, `flip`, `delay 20` through `delay 10000`, `play`, `stop`                  |
| Revise       | `undo`, `redo` for up to 24 session edits. Moving the cursor and previewing art are free.                                                       |
| Exchange     | `export` prints a single JSON line on stdio. Use the world or web snapshot for the same JSON. Paste `import ` followed by the JSON on one line. |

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

Use the pinned ID toolchain on a Fleet runner. `core/App.roc` includes 15 inline `expect` tests. From `pkgs/id`, with the shared catalog present, run

```sh
roc test apps/sprite-studio/core/main.roc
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
- Select **Kenney packs** for the searchable index. The shipping sample is **Tiny Town**. On Launchpad, **All catalog artwork** also searches 48,192 individual PNG entries in 155 Kenney collections. **Kenney images** limits results to that index. The pack directory includes more formats. For a missing or newer pack, import its ZIP or folder.

Use **Export → Sprite JSON** for standalone data and **Original base** when sharing a patch whose underlying sprite is not installed elsewhere. Keep a downloaded copy when using a temporary browser profile. Direct URL loads require HTTPS and CORS. Reading an ID graph through the browser needs the same-origin ID web API. Use graph proposal import/export for offline exchange.

## Launchpad public gallery

Open **Sprite Studio** in Launchpad or visit `/try/sprites/`. The public gallery works without an account. You can search by exact name, slot, SHA-256 or graph object ID. **Save** keeps a named copy in this browser's IndexedDB. Deleting that copy leaves public versions available.

**Share** previews the actual pixels. Apply any preview effects that should become part of the artwork first. Choose **Publish to public gallery** to put up to 1 MiB of canonical frames on the public ID graph. If prompted, sign in with a Launchpad ID and confirm publication. Send the returned URL to anyone. Selecting included artwork or using its public name in a host can cache the stock pixels in the graph. Only a signed publication shares your own pixels. No account is needed to download, draw, export, or keep a device copy. A remix keeps its public parent even after saving and reopening the device copy.

Choose **Play in Pacifism** for an eight-frame 24 × 24 hero. To keep a hero private, use **Save** in the editor, then open **Customize pilot → My drawings** in Pacifism on this browser. Switch between **Included**, **My drawings** and **Community** to preview compatible pilots. Choose **Use pilot** to remember one for this game or **Use default** to clear the preference. Pacifism maps custom colors to Grove and imports the smallest compatible skin patch. Very dense edits may exceed its 24 KiB checkpoint budget. The original public image remains unchanged and the game keeps its existing pilot if loading fails.

### Referencing catalog artwork

Search names, tags and collections, or paste an exact name, SHA-256 or graph ID and press Enter. Selecting a catalog entry requests an ID without a sign-in. **Copy ID** gives another app a stable key. The first reference stores verified frames and a descriptor in the public graph. Later requests for the same catalog version and name reuse it. Browsing thumbnail pages alone does not publish or cache full sprites in the graph. The first load of a mirrored entry needs network access. The graph scales large Kenney images to fit 512 pixels per side and 84,000 pixels in total. Import a downloaded source when original resolution is important.

A personal drawing stays on this device unless you publish it. Local names and hashes resolve here first. To search only on the device, choose **My sprites**. A graph ID pins a specific public descriptor. SHA-256 pins the canonical sprite bytes, so the same bytes under two descriptors still resolve. Ambiguous public names require an ID or hash.

### Reuse from a Launchpad host

Import the served module from an app on the same origin. Give each customizable slot a distinct preference key. The picker loads its own styles.

```js
import { createCatalog, frameIndex, paint } from "/try/sprites/sdk.mjs";

const catalog = createCatalog();
const { items, total, next } = await catalog.search({ q: "forest", limit: 24 });
const id = await catalog.reference("hero/scout");
let { sprite } = await catalog.resolve(id);
const picker = catalog.customize(document.querySelector("#outfit"), {
  key: "meadow/runner",
  base: "hero/scout",
  label: "runner",
  apply(art) {
    sprite = art;
  },
  notify(message) {
    document.querySelector("#status").textContent = message;
  },
});
await picker.restore();
const canvas = document.querySelector("canvas");
function render(time) {
  paint(canvas, sprite, frameIndex(sprite, time));
  requestAnimationFrame(render);
}
requestAnimationFrame(render);
```

For another page, pass the same search options and `cursor: next` while `next` is non-null. The default catalog combines the included and mirrored lists. Use `source: 'included'`, `'kenney'` or `'community'` to narrow it. Filter by `slot`, `width`, `height` and `frames`. Community pages have a server cursor and no total. Search never changes the active sprite.

Use `prepare` for asynchronous conversion, and return `false` from the synchronous `apply` callback if the game cannot accept a result. Use `onOpen` and `onClose` to pause and resume play. Call `picker.destroy()` on unmount. Use [Roc requests and bindings](../../packages/id-sprites/ROC.md) to send validated, indexed frames into the Roc model. Keep simulation, hit boxes and authority independent of appearance.

Public descriptors carry a content-addressed blob, dimensions, frame count, slot, SHA-256 and a remix edge when applicable. Publishing excludes device paths, account credentials and editing history.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `sprite-studio` (`name = "Sprite Studio"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/sprite-studio`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "screen"`, `line_mode = true`
- **WebAssembly bundle:** `web/sprite-studio-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (pixel editing itself stays pure inside the Roc model, while playback requests the host timer capability)
- **Host capability subscription (`wants`):** `core/App.roc` emits `{"v":1,"subscribe":["time.tick:50"],"requests":[]}` while `m.playing` is true, and `{}` when stopped.

## Copy-the-target challenge (game)

`challenge` blanks the canvas (base sprite and theme are preserved) and
shows a target pattern to copy into the top-left corner (target grid
under the canvas on both the screen and stdio surfaces, under a `GOAL:`
line; a `DANGER:` warning fires as the move budget runs low). A canvas
smaller than the target refuses the level instead of letting the visible
intersection pass. Paint it exactly with the usual draw commands — ink
outside the target counts as wrong — then `check`. Five levels grow the
target 3x3 to 7x7 and each `next` also advances the ink variant; the
host seed picks the first variant (seed 0 is the legacy pattern). The
move budget is 3x the painted cells (exceeding it loses the level),
`hint` parks the cursor on the first wrong cell with the right ink set
(-25 from the level bonus, at most 3 hints per level), and the hint debt
survives `restart` and quit/resume — every retry also advances the
variant, so a memorised or hinted pattern cannot be replayed for free.
Structural editor escapes (undo, clear, blank, flip, frame edits, delay,
open, import, play) are locked mid-challenge and refused with a DANGER
notice; junk commands likewise change nothing but the notice. `restart`
retries the current level with the banked score kept, `quit` pauses back
to the editor, and `challenge` resumes a paused level instead of
resetting the campaign. Clearing level 5 wins the campaign with an S-F
grade (perfect play scores 4160; the slowest hinted clear scores 2125).
The declared `Buttons:` rows are state-aware and every label is a
verbatim typed command: the editor offers
`Buttons: [challenge] [paint] [play] [theme] [help]`, a live level
offers `Buttons: [w] [a] [s] [d] [+] [-] [paint] [check]` plus
`Buttons: [erase] [hint] [restart] [quit]` (enough to win button-only),
a banked level offers `[next]`, and a lost level offers
`[restart] [quit]`. Commands are case-insensitive (sprite names keep
their case). Challenge state, including the variant, rides in records
and the IDSP1 snapshot (older patches restore with it off and variant 0;
a present challenge must be a reachable state — hint cap, exact loss
budget, payout-consistent score, and a live canvas no more painted than
the moves spent — or the whole patch is rejected).

## Related CI Schedules & Registry

Nightly validation for `pkgs/id` (including the authored ID app transcript oracles
in `guard` and the full `pkgs/id` flake check) runs via
[`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
(`41 8 * * *` daily 08:41 UTC + `workflow_dispatch`, 10–360 min per-job timeout).
The canonical inventory of repository and fleet schedules is maintained in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
(`#17379`).
## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (1,152 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), and build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) at base commit `dd8dee0c0386` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "sprite-studio"`, `name = "Sprite Studio"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/sprite-studio"`.
- **Platforms & bundle:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "screen"`, `line_mode = true`, and `wasm_bundle = "web/sprite-studio-web.wasm"` matches `web/build.sh`.
- **Purity, capabilities & source anchors:** `purity = "impure"` and `permissions = ["time.tick"]` match `wants` (`core/App.roc:220-225`, subscribing to `time.tick:50` when `m.playing` and returning `"{}"` otherwise), with `App.program` (`46`), `App.stdio_program` (`53`), `snapshot` (`573`), `records` (`580-584`, emitting `"app_id":"sprite-studio"`), `restore` (`734`), `layout` (`813-814`), and `15` inline `expect` checks (`874-1127`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app sprite-studio` alongside `roc test pkgs/id/apps/sprite-studio/core/main.roc`.
