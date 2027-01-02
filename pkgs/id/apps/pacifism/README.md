# Pacifism (Shepard Mode)

A platform-agnostic Roc Geometry Wars Pacifism / Shepard arcade game built on deterministic fixed-point integer physics.
No weapons: fly through the center of explosive gates to detonate pursuing chasers and chain your multiplier while avoiding lethal gate posts.

- App manifest (`app.toml`): `id = "pacifism"`, `name = "Pacifism"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/pacifism"`, `wasm_bundle = "web/pacifism-web.wasm"`
- Deterministic fixed-point simulation logic: `game/Game.roc` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`), with `purity = "impure"`, `permissions = ["time.tick"]`, `default_surface = "screen"`, `line_mode = false`; `game/Game.roc:733-738` (`wants = |model|` at line 734) returns `"{}"` when `model.paused or model.phase != "playing"` and `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` during active play
- Living specifications: conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) (`time.tick:100` subscription matching `purity = "impure"` and `permissions = ["time.tick"]`)
- `roc-world` target: `program/main.roc` (`program = Game.program`)
- `roc-web-wasm` target: `web/main.roc` (`program = Game.program`, `web/pacifism-web.wasm`)
- `roc-stdio` target: `stdio/main.roc` (`Inspect.stdio_resettable(Game.program)`; `stdio/build.sh` delegates to `pkgs/id/scripts/build-midway.sh`)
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

For verification on Fleet, run `roc test game/main.roc` (16 inline `expect` tests in `game/Game.roc`), build `program/build.sh`, `web/build.sh`, and `stdio/build.sh`, then run `node test-pilots.mjs` from this directory.

A host may also pass one complete IDSP1 JSON string as a player event to install a Studio skin. Use a stock hero as the base, keep the eight frames, use indexed colors and limit the serialized patch to 24 KiB. C returns to the built-in collection. The game saves a custom patch with the checkpoint and verifies it against the installed catalog on restore.

## Quarters, pause, next run, warnings

Each quarter has a score goal — 3000 in quarter 1 (the opening gate alone scores 2250, so a win takes at least a second beam), then 2000 more per quarter. The HUD and the side strip show live `score/goal` and points left. Reaching the goal wins the quarter (`phase = "won"`, records outcome `"won"`); dying on the winning press still loses. A legacy endless save already past the goal clears its quarter on the next contact, not on load.

`Enter`/`continue`, `next`/`n` and `rematch`/`again` start the next quarter: fresh seed, same mode, walls, curve, pilot and palette, but a higher goal, one extra opening chaser, faster chasers (+3 speed per quarter) and faster spawns. `restart`/`reset`/`replay`/`r` replays the same quarter and seed. Enter during play only explains itself; it never skips a live quarter. Quarter and the last notice are checkpoint fields only when non-default, so a quarter-1 checkpoint with no notice is byte-identical to the legacy format, and older checkpoints load as quarter 1.

`pause`/`resume`/`p` freezes the clock (the tick subscription drops while paused, won or lost; the checkpoint carries the pause). Restart, next, pilot, palette, mode and help all still work while paused; only flight is frozen. Aliases canonicalise in any common casing: `shepard`/`herd`, `pacifism`, `m`/`mode` toggles herding, `c`/`pilot`, `v`/`theme`/`palette`, `h`/`help`/`hint`/`?`, and `up`/`north`, `down`/`south`, `left`/`west`, `right`/`east` alongside WASD/arrows. Unknown buttons answer with a notice instead of silence.

Keyboard flight resolves gate/post/chaser contact on the press, like the stick. The footer and side strip always show the buttons (`[wasd]`, `[p] pause`, `[n] next`, `[r] reset`, `[h] hint`, `[m] mode`, `[c] pilot`, `[v] theme`), a `thread | / dodge o/* / hit goal` hint, and state feedback: gate points and blast count, spawn arrivals, pause/mode/palette changes, and why a run ended. Warnings escalate in the footer: `DANGER!` for a chaser within three cells, `Near post!` beside a lethal post (classic walls only), and `SWARM` at twelve or more chasers.

## Host ABI & Platform Contracts

This app targets the canonical Roc host ABI and capability contracts documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md):

- **World host (`program/main.roc`):** binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program`, defined at `game/Game.roc:65-75`) targeting the Wasm32 8-callback Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`); standalone `program/build.sh` runs `packages/id-sprites/ensure-gallery.sh` and builds `program/pacifism.wasm`.
- **Web WASM adapter (`web/main.roc`):** binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`, `route = "/pacifism"`, `mode = "adapter"`) targeting the 8-callback Web Wasm ABI v1 (`web_*`); standalone `web/build.sh` runs `packages/id-sprites/ensure-gallery.sh` and builds `web/pacifism-web.wasm`.
- **Stdio host (`stdio/main.roc`):** binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and wraps `Game.program` with `Inspect.stdio_resettable(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc), targeting the native `x64musl` and `arm64musl` 3-callback stdio host (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)); `stdio/build.sh` delegates to `pkgs/id/scripts/build-midway.sh` to produce `stdio/pacifism-stdio`.
- **Manifest & capability parity ([`app.toml`](app.toml) vs [`game/Game.roc`](game/Game.roc)):** `app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh", "roc-stdio"]`, `default_surface = "screen"`, `line_mode = false`, `purity = "impure"`, and `permissions = ["time.tick"]`, matching `game/Game.roc:733-738` (`wants` returns `"{}"` when `model.paused or model.phase != "playing"` and `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` during active play) with zero runtime ABI drift.
- **Repo-root verification (`16` inline `expect` checks in `game/Game.roc` + pilot test suite):**

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/pacifism/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pacifism/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pacifism/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pacifism/stdio/build.sh
node pkgs/id/apps/pacifism/test-pilots.mjs
```

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T22:21:23Z` (`origin/main` `9844a8a7c7f3`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                         | Verified source / contract alignment                                                                                                                                                                                                                                            |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "pacifism"`, `name = "Pacifism"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`                                                                                            | Matches `records` `app_id = "pacifism"` (`game/Game.roc:721`) and directory `pkgs/id/apps/pacifism/`.                                                                                                                                                                           |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                         | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:75`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/pacifism.wasm`.                                             |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/pacifism"`                                                                                                                                                                           | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/pacifism-web.wasm`.                                                                            |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`, `roc-stdio`), `default_surface = "screen"`, `line_mode = false`, `wasm_bundle = "web/pacifism-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L12`) binds `Inspect.stdio_resettable(Game.program)` via `id-midway-kit`; [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 16 inline `expect` checks (`L929-1119`). |
| `[platforms]` (capabilities) | `purity = "impure"`, `permissions = ["time.tick"]`                                                                                                                                                                  | `wants` (`game/Game.roc:733-738`) returns `"{}"` when `model.paused or model.phase != "playing"` and `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` during active play, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                     |
