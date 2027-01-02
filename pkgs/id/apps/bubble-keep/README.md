# Bubble Keep

Five-stage _Bubble Bobble_-inspired single-screen arcade platformer written in pure Roc (`roc-world`, `roc-web-wasm`, `roc-stdio`).

## Controls

Goal: trap and pop every foe (`F:` in the HUD counts who is left) across
all five stages. Clearing Stage 5 **wins** the run (plus a 1000-per-life
bonus); `[Next]` then starts a harder loop (angry foes, tougher King
Slime, faster ticks) and `[Restart]` starts fresh. Losing your last life
ends the run. `[Hint]` always names the goal or the current DANGER
(ghost, angry bubble, hurry timer).

Every control below works identically as a key, as the declared button
row in the view (`[Left][Right][Jump][Bubble][P][?]`, plus `[Down]`,
`[Hint]`, `[Next]`, `[Restart]` in help/status), and as a capitalised
word typed in a text box / terminal (`Left`, `Jump`, `Bubble`, `Restart`,
`Space`, `Esc`, …) — all spellings canonicalise to the same command.

| Key                             | Action                                                               |
| ------------------------------- | -------------------------------------------------------------------- |
| `a` / `d` or `←` / `→`          | Move left / right (2 tiles/step with Speed Candy)                    |
| `w` / `↑` / `Space` / `k`       | Jump (passes UP through one-way platforms; bounce on empty bubbles!) |
| `s` / `↓`                       | Fast-fall (cancels a rise)                                           |
| `f` / `z` / `x` / `j` / `Enter` | Blow bubble (traps enemies; hits King Slime on Stage 5)              |
| `p` / `pause` / `resume`        | Pause / resume (stops `time.tick` subscription)                      |
| `?` / `h` / `help`              | Toggle filled help overlay (`Esc` closes)                            |
| `hint`                          | Show goal / current DANGER                                           |
| `n` / `next` / `Enter`          | Skip stage-clear pause; after winning, start next loop               |
| `r` / `reset` / `restart`       | Restart run (preserves `best_score`)                                 |

## Stages & Enemy AI

1. **Sunny Atrium** — 3 Hoppers, gentle center updraft, center wrap-around pit.
2. **Twin Vents** — 2 Hoppers + 1 Spitter (2-tick telegraph fireball), cross-breeze, twin side pits.
3. **Updraft Tower** — 2 Hoppers + 1 Spitter + 1 Diver (anti-gravity diagonal tracker), strong diagonal updraft.
4. **Cyclone Vault** — 1 Hopper + 2 Spitters + 2 Divers, counter-clockwise vortex current, wide center pit.
5. **Slime Citadel (Boss)** — King Slime (`6 HP`, `+2 HP` per loop) + Hopper escorts, converging arena currents.

## Core Mechanics

- **One-way platforms**: jump up through from below and land solidly on top while descending.
- **Wrap-around floor/ceiling pits**: falling through a bottom gap wraps cleanly out the ceiling.
- **Bubble trapping & chain-pop combos**: trap enemies in floating bubbles, then jump into or push them to flood-pop adjacent trapped bubbles for `2x` / `4x` / `8x` multipliers and ricocheting fruit/gem pickups.
- **Tactical bubble-stepping**: falling onto an empty floating bubble bounces you skyward to reach high ledges.
- **Angry breakout**: unpopped trapped bubbles turn angry (red) at `age >= 24` and break out fast at `age >= 36`.
- **Hurry-up escalation**: at `T <= 25` the music speeds up; at `T == 0` a relentless Ghost chaser (`&`) spawns ignoring platforms.
- **Candy power-ups & EXTEND**: Speed (`S`), Long-Range (`L`), Rapid-Fire (`R`), Lightning row-bolt (`Z`), Fire drop (`F`), and `EXTEND` letters (`+1` extra life at 5/5).

## Audio & Sprite Data

- `records.audio_cues`: per-tick cues cleared on the next update (`jump`, `bubble`, `trap`, `pop`, `chain`, `pickup`, `hurt`, `hurry`, `stage_clear`, `game_over`).
- `records.music` & `records.mml`: 6 strictly valid MML tracks (`t`, `v`, `o`, `l`, notes `a-g`/`r`, `#`/`-`, durations, `<512 B`).
- `Game.palette`, `Game.sprites`, `Game.sprite_manifest_json`: embedded Grove-compatible 33-color palette and 8×8 indexed pixel sprites (no external `Gallery.roc` dependency).
- `records.scene`: compact bounded JSON snapshot of board geometry, player, boss, ghost, bubbles, and enemies.

## Manifest & Wants Contract (`app.toml`)

- **App:** `id = "bubble-keep"`, `name = "Bubble Keep"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "platformer"]`
- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/bubble-keep"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "screen"`, `line_mode = false`, `wasm_bundle = "web/bubble-keep-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`. In `game/Game.roc:2031-2040` (`wants = |m|` at line 2032), while `phase == "playing"` and neither `paused` nor `show_help`, `Game.program.wants` emits `{"v":1,"subscribe":["time.tick:<ms>"],"requests":[]}` starting at `240` ms and stepping down by `(loop - 1) * 25 + (stage - 1) * 8 + (30 if ghost_active)` to a `110` ms floor; otherwise it emits `"{}"`.

## Host ABI & Platform Contracts

This app targets the canonical Roc host ABI and capability contracts documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) ([capability protocol](../../examples/roc-world/ABI.md#capability-protocol)), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md):

- **World host (`program/main.roc`):** binds `Game.program` against [`examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc); `program/build.sh` delegates to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh) to produce `program/bubble-keep.wasm`.
- **Web WASM adapter (`web/main.roc`):** binds `Game.program` against [`examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`route = "/bubble-keep"`, `mode = "adapter"`); `web/build.sh` delegates to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh) to produce `web/bubble-keep-web.wasm`.
- **Stdio host (`stdio/main.roc`):** wraps `Game.program` with `Inspect.stdio(Game.program)` via [`packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc) targeting [`examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig); `stdio/build.sh` delegates to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh) to produce `stdio/bubble-keep-stdio`.

## Build & Test

From the repository root inside the pinned `pkgs/id` Nix shell:

```bash
nix develop ./pkgs/id --command roc check pkgs/id/apps/bubble-keep/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bubble-keep/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bubble-keep/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bubble-keep/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bubble-keep/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/bubble-keep/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/bubble-keep/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/bubble-keep/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/bubble-keep/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/bubble-keep/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app bubble-keep
```

`program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh); `game/Game.roc` contains `47` inline `expect` checks and `stdio/main.roc` contains `4` inline `expect` checks (`51` total).

## Fleet Schedule & CI Governance

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), [`stdio/main.roc`](stdio/main.roc), and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "bubble-keep"`, `name = "Bubble Keep"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "platformer"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/bubble-keep"`.
- **Platforms & purity:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "screen"`, `line_mode = false`, `wasm_bundle = "web/bubble-keep-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Source anchors:** `Game.program` (`game/Game.roc:134-144`), `layout` (`2028-2029`), `wants` emitting `time.tick` (`2031-2040`), `records` (`2060-2061`), `snapshot` (`2120-2121`), `restore` (`2255-2256`), and `51` inline `expect` checks (`47` in `game/Game.roc` and `4` in `stdio/main.roc`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app bubble-keep` alongside the `roc check` and `roc test` commands above.
