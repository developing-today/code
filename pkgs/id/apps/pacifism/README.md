# Pacifism (Shepard Mode)

A platform-agnostic Roc Geometry Wars Pacifism / Shepard arcade game built on deterministic fixed-point integer physics.
No weapons: fly through the center of explosive gates to detonate pursuing chasers and chain your multiplier while avoiding lethal gate posts.

- App manifest (`app.toml`): `id = "pacifism"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/pacifism"`, `wasm_bundle = "web/pacifism-web.wasm"`
- Deterministic fixed-point simulation logic: `game/Game.roc` (`purity = "impure"`, `permissions = ["time.tick"]`, `default_surface = "screen"`, `line_mode = false`, `wants` returns `{"v":1,"subscribe":["time.tick:100"],"requests":[]}`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (`web/pacifism-web.wasm`)
- `roc-stdio` target: `stdio/main.roc` (note: standalone `stdio/build.sh` is not checked in yet)
- Additional declared gateway targets in `app.toml`: `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

## Run settings

Open **Settings** above the arena to choose **Safe walls** or **Lethal posts**.
Changing the rule starts a new run with the same seed and pilot. Moving the
stick starts the clock. A restart or checkpoint load preserves the run’s rule.
Older checkpoints retain lethal posts if no wall setting was recorded.
New browser runs start with slower chasers and fewer new arrivals, reaching
the original spawn rate after ten seconds and speed after eighteen seconds.
Existing saves and seed links without a difficulty profile keep their old behavior.

- Red gate posts end a classic run. Mint rings are safe to touch in Safe walls.
- Cross the gold beam between posts to score in either mode.
- Chasers still end a run. The outside edge of the arena always stops movement safely.

Choose the stick side, steering response and arena background from the same menu.
Precision gives more control near the center. Quick reaches higher speeds earlier.
Every response uses the same speed limit. These choices also work offline.
Select **Full screen** to expand the arena and **Exit** to return. In landscape,
the two controls sit on opposite sides of the arena.

**Copy starting link** in hosted play shares the seed, wall setting and difficulty profile (when set).
Opening a starting link leaves your usual automatic checkpoint alone. Use
**Save here** to keep that run in your manual slot.

A host can reproduce the opening by instantiating the game with the decimal
`records.seed` and sending `records.initial` as player 1’s first event.
For example, `{"action":"pacifism.start","walls":"safe","curve":"ramp-v1"}`
starts a fresh run with the gentler opening. Omit `curve` for legacy pacing.
Existing replays using `"cap"` instead of `"action"` still load. This is a local game action, not a host capability. Use `"classic"` for lethal posts. Malformed rules are ignored. The settings
slot is `id.pacifism.settings.v1`. Only the start event affects gameplay rules.

## Choose a pilot

In Launchpad, open **Live** and choose **My sprites** to see your Sprite Studio saves. Tap a drawing to preview the pilot, then choose **Use pilot**. The game fits an independent copy into the eight-frame slot and maps its colors to the game palette. A still image stays still. Studio keeps the original dimensions, colors and frames. On Android, the offline player and an external browser each have their own storage.

Select **Packs** to browse pinned artwork. You can also start in Sprite Studio with **Play saved sprite in Pacifism**. Only the current tab receives the name of the selected drawing. Choosing it does not publish it.

Drag the stick to steer in any direction. Its distance from the center sets the speed. You can also hold two arrow keys together.

Press **C** to change the pilot and **V** to change the palette. The portrait animates on the same 100 ms clock as the arena. It appears beside the action at 68 columns or below it on narrow screens with 40 rows. Smaller views keep the original 40 × 22 board.

Your choices survive a restart and travel with the checkpoint. Older saves open with the pilot in the grove palette. The game allows only compatible heroes from [ID Sprites](../../packages/id-sprites). The portrait leaves the collision positions, score and random stream alone.

For verification on Fleet, run `roc test game/main.roc` (13 inline `expect` tests in `game/Game.roc`), build both `web/build.sh` and `program/build.sh`, then run `node test-pilots.mjs` from this directory.

A host may also pass one complete IDSP1 JSON string as a player event to install a Studio skin. Use a stock hero as the base, keep the eight frames, use indexed colors and limit the serialized patch to 24 KiB. C returns to the built-in collection. The game saves a custom patch with the checkpoint and verifies it against the installed catalog on restore.

## Pause, next run, danger

`pause`/`p` freezes the clock (the tick subscription drops while paused or lost; the checkpoint carries the pause). `next`/`n` starts a fresh seed with the same mode, walls, curve, pilot and palette; `restart` replays this seed and now keeps Shepard mode. Keyboard flight resolves gate/post/chaser contact on the press, like the stick. The footer shows button rows and a `DANGER chaser close!` warning when a chaser is within three cells.
