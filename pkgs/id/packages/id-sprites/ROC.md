# Drawing with Roc

Use this package with a pure Roc world. Hosts supply elapsed milliseconds, local preferences and any external files. Gameplay can continue to work in a text-only view.

## Build the catalog

Run `bash packages/id-sprites/ensure-gallery.sh` from `pkgs/id` before invoking the pinned Roc compiler. The script writes a generated, ignored `Gallery.roc` beside `Sprites.roc` and refreshes stale data atomically. It uses Node and the bundled artwork, with no network access. The generated Roc module stands alone at runtime.

For a game package at `apps/<game>/game/main.roc` add the dependency alongside the platform-neutral world package.

```roc
package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    sprites: "../../../packages/id-sprites/package.roc",
}
```

## Animate, recolor and layer

Each `Asset` has a stable name, slot, width, height, hash and list of frames. Decode at selection time and keep the result in local presentation state. Time advances only when the caller supplies it. The first frame starts at zero and every boundary belongs to the next frame.

```roc
import sprites.Sprites
import lib.Screen

# One-time selection. A missing or incompatible saved skin keeps the scout.
select_actor : Str -> Try(Sprites.Asset, [Missing])
select_actor = |preference| match Sprites.lookup("hero/scout") {
    Err(_) => Err(Missing)
    Ok(base) => Ok(Sprites.skin(base, preference))
}

# Three parts of a looping clip. Preserve a usable pose if a clip is unavailable.
make_walk : Sprites.Asset -> Sprites.Asset
make_walk = |actor| {
    pause = Sprites.hold(actor, 0, 360) ?? actor
    walk = Sprites.clip(actor, 0, 8) ?? actor
    settle = Sprites.hold(actor, 7, 150) ?? actor
    Sprites.sequence([pause, walk, settle]) ?? actor
}

# Draw a delayed, one-shot sparkle over a moving character.
scene_view : Sprites.Asset, Sprites.Asset, U64 -> Str
scene_view = |walk, sparkle, time| {
    front = Sprites.layer(sparkle, 12, 0)
    scene = Sprites.scene(48, 32, [
        Sprites.layer(walk, (time / 80) % 24, 8),
        { ..front, start_ms: 360, looping: Bool.False },
    ], time)
    shifted = Sprites.shift(scene, 15, 18, time / 100)
    Screen.render_rows_json(48, 16, Sprites.icon_rows("tide", 48, shifted))
}
```

Use `Sprites.pose(asset, elapsed_ms)` for a single looping sprite or `Sprites.once` to keep its final frame. `Sprites.chain(a, b)` appends two clips with the same footprint. `Sprites.sequence` accepts a list. A composite has an empty hash because it no longer represents its pinned source. A sequence made of different roles gets the slot `clip`. The in-memory clip budget is 256 frames, at most 1,048,576 pixels total, 512 by 512 per frame and 1–60,000 ms per pose. The scene canvas clips at its right and bottom edges and is limited to 1,024 by 1,024. Prefer small viewports and reuse loaded assets.

## Accept a player’s choice from Launchpad

A player can try a skin immediately with `Sprites.skin(base, key)` when the artwork ships with the app. The key may be a name, a bare SHA-256 digest or a digest prefixed with `sha256:`. To look up artwork before picking a fallback, call `Sprites.resolve(key)`. Both functions work offline.

For a public catalog item or remix, ask the host to resolve it **once when the player selects it**. Keep the current sprite on screen until the request returns. Use a graph ID to keep a specific revision across sessions.

```roc
import sprites.Sprites

choose : Sprites.Asset, Str -> Sprites.Request
choose = |current, key| Sprites.request(current, key)

accept : Sprites.Asset, Str, Sprites.Reply -> Sprites.Asset
accept = |current, selected_key, reply|
    Sprites.bind(current, selected_key, reply)
```

The host receives a record with `key`, `slot`, `width`, `height` and `frames` (a count). Here is the browser side for an app with a typed host adapter.

```js
import { createCatalog, bindSprite } from "/try/sprites/sdk.mjs";
const catalog = createCatalog();

async function loadChoice(request) {
  try {
    return await bindSprite(catalog, request);
  } catch (error) {
    // Leave the current skin in place. Let the player retry or choose another.
    console.warn(error.message);
    return null;
  }
}
```

Pass a successful reply through the app's data adapter to `accept`, with the **current** selection key. A late reply for a previous selection leaves the current appearance unchanged. The adapter must transport the typed record. For string-only hosts such as the current ID player, use the [Pacifism IDSP1 example](../../apps/sprite-studio/README.md#launchpad-public-gallery) to deliver a compact patch instead. Do not put an entire indexed asset in a size-limited text event.

| Reply field  | Use                                                                                    |
| ------------ | -------------------------------------------------------------------------------------- |
| `key`        | Original request key, checked again at binding time                                    |
| `id`         | Immutable public graph descriptor ID for bookmarks, links and saved preferences        |
| `sha256`     | Digest of the canonical source pixels and metadata, before palette conversion          |
| `asset`      | Indexed `Sprites.Asset` compatible with the requested slot, dimensions and frame count |
| `asset.hash` | Digest of the canonical Grove-colored sprite after palette conversion                  |

The browser verifies the graph bytes and hashes. The pure Roc code checks the returned identity and geometry before using a replacement. A different trusted host must perform the same integrity checks. Only an explicit public reference should trigger catalog caching. Device-only edits stay local until a player publishes them. For exact RGB output use the verified `sprite` from `catalog.resolve(key)` directly in a full-color renderer.

## Select a representation

| Function                                                               | Result                                                                                                                                           |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `Sprites.names`, `Sprites.themes`                                      | Available names in this build                                                                                                                    |
| `Sprites.by_hash(digest)`                                              | Bundled asset by 64 lowercase SHA-256 digits                                                                                                     |
| `Sprites.variants(base)`                                               | Names matching slot, dimensions and frame count                                                                                                  |
| `Sprites.for_slot("hero")`                                             | Every name in a slot, before checking geometry and timing                                                                                        |
| `Sprites.valid(asset)`                                                 | Structural check (`1–512` px per side, `1–256` frames, `<= 1,048,576` total pixels, non-empty `slot`, `1–60,000` ms/frame, pixel indices `0–32`) |
| `Sprites.compatible(base, candidate)`                                  | Matching `slot`, dimensions, and frame count plus `Sprites.valid(candidate)`                                                                     |
| `Sprites.duration(asset)`                                              | Total clip period in milliseconds (each frame clamped to `1–60,000` ms)                                                                          |
| `Sprites.frame_count(asset)`, `Sprites.is_animated(asset)`             | Frame count and whether the asset has more than one frame                                                                                        |
| `Sprites.pixel_count(asset)`                                           | Pixel footprint (`width * height`) of each frame in the asset                                                                                    |
| `Sprites.opaque_pixel_count(frame)`, `Sprites.has_transparency(frame)` | Non-transparent (`!= 0`) pixel count and whether any pixel is transparent (`0`)                                                                  |
| `Sprites.once_layer(asset, x, y, start_ms)`                            | Non-looping `Layer` anchored at `start_ms` for one-shot effects                                                                                  |
| `Sprites.tile("grass", Sprites.mask(n, e, s, w))`                      | Terrain for matching neighbors. NESW uses bits 1, 2, 4 and 8                                                                                     |
| `Sprites.palette("grove")`                                             | 33 strings. Zero is clear and 1–32 are six-digit RGB hex colors (unrecognized themes fall back to `"grove"`)                                     |
| `Sprites.tint_rows(theme, width, frame)`                               | Two terminal columns per pixel and one text row per pixel row                                                                                    |
| `Sprites.icon_rows(theme, width, frame)`                               | One column per pixel, two pixel rows per text row                                                                                                |
| `Sprites.rows(width, frame)`, `Sprites.thumbnails(width, frame)`       | Full or compact terminal rows with the default `"grove"` theme                                                                                   |
| `Sprites.resolve_slot(pack, slot, base)`                               | Apply a festival/event `ThemePack` override via `skin`, preserving `base` if missing or incompatible                                             |
| `Sprites.label_for(pack, item, fallback)`                              | Look up a festival/event display label with a safe fallback                                                                                      |
| `Sprites.encode_slot_manifest(assets)`                                 | Emit a canonical JSON array (`name`, `slot`, `width`, `height`, `frames`, `hash`) for host theme binding (`resolveThemeManifest`)                |

`Sprites.ThemePack` records carry `theme_id : Str`, `base_theme : Str`, `slot_overrides : List({ slot : Str, replacement : Str })`, and `item_names : List({ item : Str, label : Str })`.

Each frame contains `ms` and row-major `pixels`. Read the palette by index for full RGB output, or send the rows to `Screen.render_rows_json` for xterm-256 rendering. `shift` cycles an inclusive palette band, leaving transparency intact. Keep hit boxes and action schedules in the game model. If the game's animation depends on exact timing, compare frame durations before accepting a replacement.

## Add user art or ship a smaller game

Prepare a private copy of the package for a particular game when generating a custom catalog. Keep other consumers on the stock gallery. From that package directory, the following examples generate a selection or apply a saved Studio diff.

```sh
node generate.mjs --include hero/scout --include hero/keeper > Gallery.roc
node generate.mjs --patch user/scout=changes.json > Gallery.roc
node web/materialize.mjs --as user/pilot --plan proposal.json > pilot.json
node generate.mjs --add pilot.json --quantize > Gallery.roc
```

Use `--add` with a canonical sprite JSON object or array. The source limit is 512 by 512, 120 frames, 600,000 pixels total, 20–10,000 ms per frame. The [host materializer](web/GRAPH.md) handles graph, URL and local reads. `--patch NAME=FILE` verifies an IDSP1 base name and digest before applying edits. Options are repeatable and `--include` selects from the final set. Build custom catalogs in a temporary file and rename on success if replacing a working catalog.

The generator accepts the stock palette exactly by default. `--quantize` explicitly maps other RGB values to the nearest stock color and makes alpha values below 128 transparent. The resulting digest describes the indexed representation, so a patch pinned to an unquantized source must be applied before quantization. To restore defaults, rerun `node generate.mjs` without options and save its output as `Gallery.roc`.

## Verification

From the stock package, run `bash ensure-gallery.sh`, `roc test Sprites.roc`, `roc test tests/package.roc` and `node --test web/generate.test.mjs web/binding.test.mjs`. The checks cover timeline boundaries, transparency, clipping, slot checks, package import, screen output and source-to-catalog round trips.

## Host ABI & Platform Contract

- **Pure zero-dependency Roc package:** [`package.roc`](package.roc) (`package [Sprites, Gallery] {}`) and [`Sprites.roc`](Sprites.roc) (15 inline `expect` tests) expose no standalone Wasm or native host ABI and declare no runtime capabilities; hosts supply elapsed milliseconds, preferences, and external files.
- **Downstream host ABIs:** Games importing `id-sprites` compile through one of the three living platform contracts: the 16-export [Plaza ABI v1](../../examples/roc-world/ABI.md) (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`), the 14-export [`roc-web-wasm` ABI v1](../../examples/roc-web-wasm/ABI.md) (`web_abi_version() -> 1`), or the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)).
- **Capability governance:** Runtime capability negotiation (`wants`) for host-bound apps is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [Scripts Test Workflow](../../../../.github/workflows/scripts-test.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) plus `workflow_dispatch`.
- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) plus `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification contract.
