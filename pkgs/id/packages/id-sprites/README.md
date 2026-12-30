# ID Sprites

A shared Roc graphics package and portable sprite editor. The original collection has 24 × 24 characters, creatures, crops, buildings, vehicles, pickups, effects, badges, patterns and auto-connecting terrain. Each sprite has a semantic slot, dimensions, a stable name and one or more timed frames. A host may change the appearance without granting the replacement control over game state.

## First use

1. Run `bash packages/id-sprites/ensure-gallery.sh` (takes no arguments; exits `2` on unexpected arguments) from `pkgs/id` in the pinned build environment. This generates the ignored `Gallery.roc` module (`Gallery`) from `generate.mjs`, `web/art.mjs`, `web/assets.mjs`, and `web/codec.mjs`. App build scripts do this automatically.
2. Import `sprites: "../../../packages/id-sprites/package.roc"` (which exposes `Sprites` and `Gallery`) in an app's core package and `import sprites.Sprites` in its module.
3. Load once with `Sprites.lookup("hero/scout")`. Select a compatible skin with `Sprites.skin(scout, "hero/ranger")`, then draw `Sprites.pose(actor, elapsed_ms)`. Use the [Roc guide](ROC.md) for a complete selection, timeline and layer example. [Pacifism](../../apps/pacifism/) is a working integration target. Additional `Sprites` helpers cover catalog discovery and hash lookup (`for_slot`, `variants`, `by_hash`), auto-tiling and structural validation (`mask` for 4-bit N/E/S/W neighbor masks 1/2/4/8, `tile` for terrain/path lookup by edge mask `0..=15`, `valid` for host-supplied asset bounds `1..=512` px, `1..=256` frames, `<= 1,048,576` total pixels, non-empty `slot`, `1..=60,000` ms frame delay, and palette indices `<= 32`, and `compatible` for slot/size/frame-count checks), geometry and frame inspection (`frame_count`, `pixel_count`, `is_animated`, `opaque_pixel_count`, `has_transparency`), timeline editing (`clip`, `hold`, `chain`, `sequence`, `shift`), composition and text rendering (`scene`, `once_layer`, `rows`, `tint_rows`, `icon_rows`, `thumbnails`), and theme pack / manifest interop (`resolve_slot`, `label_for`, `encode_slot_manifest`).
4. Open [Sprite Studio](../../apps/sprite-studio/) to edit a base. Native users can type `open hero/pilot`, `dot 0 0 17`, `dupe`, `delay 160` and `export`. Web users can paint directly, preview a swap, and export a patch, full sprite, PNG or graph proposal. The editor does not publish on export.

### Exported Roc types and catalog helpers

`Sprites.roc` exports six public record type aliases alongside the functions above:

- `Sprites.Frame` (`{ ms : U64, pixels : List(U64) }`) — a single timed sprite frame.
- `Sprites.Asset` (`{ name : Str, slot : Str, hash : Str, width : U64, height : U64, frames : List(Frame) }`) — a decoded sprite asset.
- `Sprites.Layer` (`{ asset : Asset, x : U64, y : U64, start_ms : U64, looping : Bool }`) — a positioned animation layer constructed via `Sprites.layer` (looping) or `Sprites.once_layer` (one-shot).
- `Sprites.Request` (`{ key : Str, slot : Str, width : U64, height : U64, frames : U64 }`) and `Sprites.Reply` (`{ key : Str, id : Str, sha256 : Str, asset : Asset }`) — host-boundary picker request/reply records for `Sprites.request` and `Sprites.bind`.
- `Sprites.ThemePack` (`{ theme_id : Str, base_theme : Str, slot_overrides : List({ slot : Str, replacement : Str }), item_names : List({ item : Str, label : Str }) }`) — theme override pack passed to `Sprites.resolve_slot` and `Sprites.label_for`.

Additional public catalog and timeline helpers in `Sprites.roc`: `names : List(Str)` (all gallery sprite names), `themes : List(Str)` (all theme IDs), `palette : Str -> List(Str)` (theme palette lookup falling back to `grove`), `resolve : Str -> Try(Asset, [Missing])` (lookup by `"sha256:..."` hash or canonical name), `duration : Asset -> U64` (total animation duration in milliseconds), `once : Asset, U64 -> Frame` (one-shot frame selection clamping at the final frame), and `layer : Asset, U64, U64 -> Layer`.

### Launchpad apps

Use the [shared catalog and player picker](../../apps/sprite-studio/README.md#reuse-from-a-launchpad-host) at `/try/sprites/sdk.mjs`. The browser host handles paged discovery, graph IDs, device preferences and compatible choices. Use `Sprites.request`, `catalog.bind(request)` and `Sprites.bind` across the host boundary. The [Roc guide](ROC.md) includes examples and the reply schema.

### Host-side use

```js
import { Library, frameIndex } from "./web/assets.mjs";
import { decodeImage, paint } from "./web/paint.mjs";
import { coreGraph } from "./web/graph.mjs";

const library = new Library({
  decodeImage,
  graph: coreGraph({ owner: "artist" }).read,
  file: (key) => readApprovedFile(key),
});
const base = library.get("hero/scout");
const candidate = await library.resolve({
  source: "file",
  key: "my-skin.idsp.json",
  name: "user/scout",
});
await library.add(candidate);
library.swap(base.name, candidate.name, { exactTiming: true });
const art = library.draw(base.name);
paint(canvas, art, frameIndex(art, elapsed), {
  theme: "tide",
  effect: "glint",
  time: elapsed,
});
```

`readApprovedFile` is a host callback returning a Uint8Array. Use a map of user-selected files, an authorized graph reader, or a pack manifest. File access is never inferred from a sprite name. Call `library.resolve("sha256:"+digest)` to find installed content. A source descriptor uses `source` set to `file`, `graph`, `url` or `bytes`, a `key` (name, digest, HTTPS address or byte buffer), and an optional SHA-256 `pin`. Only trusted hosts choose network endpoints. Remote servers must allow the browser origin. The standalone browser editor can use HTTPS. Launchpad accepts local files and [public graph artwork](../../apps/sprite-studio/README.md#launchpad-public-gallery). A dedicated import worker can also download a user-entered HTTPS URL without credentials, redirects or referrer. Other editor requests stay on the Launchpad origin. [Graph adapters and materialization](web/GRAPH.md) cover native and same-origin ID stores. Hosts must opt into writes.

The [Kenney importer](tools/kenney/README.md) creates a manifest and content-addressed files. Use `library.fromPack(entry, read, entry.frames?.[0], "tile")` to load one atlas region. ZIPs are local inputs in the editor. The editorial index is a point-in-time discovery aid. Pack entries link to Kenney and can change or retire. Only [Tiny Town](tools/kenney/tiny-town/) is included as third-party art. It has 132 CC0 tiles. Other downloads are opt-in. Imported models, sounds, fonts and vector sources remain files for their respective hosts.

## Portable data

The exact UTF-8 JSON encoded by `encode` is the source identity. The fields, in order, are `name`, `slot`, `width`, `height`, `frames` (`name` and `slot` must pass `validName`: at most 240 chars of slash-separated `[\w.-]+` segments, rejecting `.`, `..`, `__proto__`, `constructor`, and `prototype`). Each frame contains `ms` and row-major `pixels`. Empty string means transparent. Other inks are `#rrggbb` or `#rrggbbaa`. The source hash excludes tags and discovery metadata. A raw file pin covers the actual bytes, including whitespace. A graph object may additionally carry ID's own content identifier. Digests prove the selected revision, not the artist's identity.

An IDSP1 patch (`{ v: "IDSP1", base, hash, frames }` plus editor defaults `frame`, `ink`, `x`, `y` from `diff()`) stores the base name and SHA-256, a `source` index for each output frame, its `ms` duration, and changed `[pixel index, ink]` pairs in `edits`. Repeated source indices express duplicates. Reordered indices express frame moves. Ink 0 clears a pixel, and 1 through 32 select the Grove swatches. The web extension allows hex ink strings. Use a full JSON export alongside the diff when a recipient lacks the base. For a custom photo or a new palette, use `--quantize` when generating indexed Roc artwork. Native Studio accepts stock bases up to 24 × 24, 10 frames and indexed edits. Oversized, conflicting, duplicate or out-of-bounds edits are rejected.

The web reader accepts at most 8 MiB per file, dimensions up to 512, up to 120 frames, at most 600,000 pixels total and 20–10,000 ms per frame. Graph proposals are limited to 1 MiB. The editor opens a raster's first frame. Use the sheet slicer for multiple frames, or JSON to keep variable timing. The local save shelf uses browser storage and can hit a quota. Keep exported copies of important work.

## Effects and customization

Eight 32-color themes (`grove`, `ember`, `tide`, `dusk`, `orchid`, `frost`, `copper`, `moon`) remap each material consistently. Theme changes leave custom inks intact. The CPU preview and GLSL ES 3 shaders support hue rotation plus the 8 `effects` modes (`natural` at index 0, then `glint`, `ripple`, `ember`, `nocturne`, `outline`, `scanlines`, and `ghost`). For WebGL 2, compile `shaders/sprite.vert` and `shaders/sprite.frag`, bind a straight-alpha sprite texture at level zero with nearest filtering and draw three vertices. Supply seconds, hue in radians and the mode index from `effects`. The CPU path also works without a GPU. Neither path runs user-supplied shader code.

Slots require matching dimensions, role and frame count. The web host can additionally restrict `allowed` names, turn off custom artwork with `allowCustom:false`, require `exactTiming`, or cap nonempty pixels via `coverage` in basis points. Keep hit boxes and action schedules in the authoritative game model. Do not let client art determine either.

## Checks

Use Fleet with Node 24, Python 3.11+, and ID's pinned Roc, Zig, Binaryen and wasm-tools. From `pkgs/id/packages/id-sprites` run the following commands.

```sh
node --test web/*.test.mjs tools/kenney/test-import-zip.mjs
python3 -m unittest discover -s tools/kenney
bash ensure-gallery.sh
nix develop ../.. --command roc check package.roc
nix develop ../.. --command roc check tests/package.roc
nix develop ../.. --command roc test package.roc
nix develop ../.. --command roc test tests/package.roc
```

See both app READMEs for the native and browser host checks. [`package.roc`](package.roc) exports `[Sprites, Gallery]` with 15 inline `expect` assertions in [`Sprites.roc`](Sprites.roc), and the [external consumer](tests/Consumer.roc) (wired via [`tests/package.roc`](tests/package.roc)) carries 24 `expect` assertions (`39` total).

Use `localFiles(input.files)` to create a file reader for a browser FileList. It resolves a selected filename or the SHA-256 of a selected file. `packReader(manifest, read).read` resolves a pack member by canonical name or source digest and verifies bytes before delivery. The reader is meant for sprite-sized inputs. Larger, non-raster members remain available through the CLI manifest.

`layoutAtlas(art)` returns a named region map with frame timing and tile masks. `paintAtlas(art, "grove")` returns both that layout and the rendered sheet in a graphical browser. The corresponding buttons under **Export → Texture atlas for a game** download PNG and JSON independently.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — `id`, daily at `08:41 UTC` (`41 8 * * *`), plus `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, daily at `07:17 UTC` (`17 7 * * *`), plus `workflow_dispatch` (`5`–`180` minute per-job timeouts).
