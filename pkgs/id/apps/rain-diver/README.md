# Rain Diver

Descend 30 rows of a clock tower before rising water seals the exit on beat 24. Bring at least one gust to cushion the landing.

| Key   | Movement on the next beat                                |
| ----- | -------------------------------------------------------- |
| A / D | Move one lane left or right and drop one row             |
| W     | Drift down one row, also the default                     |
| S     | Dive straight down two rows                              |
| X     | Spend a gust to cross three rows, including solid grates |

Collect updrafts (^) to carry up to three gusts. Empty tanks make **X** a drift. A grate (#) spends a held gust to cushion the hit; with no gust it ends the dive. Grate openings are two lanes wide and the view warns before each grate. Inputs queue three deep between beats, so quick steering is played instead of dropped. Odd seeds mirror the shaft. The diver is **v**, or **V** on a gust. Landing with no gust is a rough landing: you finish, but earn no soft-landing bonus. Press **R** after a dive to retry.

Each row scores 10 points. Each collected gust adds 10 and each remaining gust adds 25. Landing safely awards five more points per beat left. The water wins a tie.

This is a solo game. The latest command is applied on each 510 ms beat. The first command starts the clock. Use **tick** on line hosts and **reset** to restart. The R2 checkpoint stores up to 24 completed beats and up to three queued commands; R1 checkpoints still restore.

The seed-zero route `s.s.s.x.s.s.s.x.s.s.x.s.s.s.` uses a period for each tick. It collects four gusts and spends three to land on beat 14 with 415 points.

## Platforms and manifest

Declared in `app.toml` (`id = "rain-diver"`, `name = "Rain Diver"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/rain-diver`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/rain-diver-web.wasm`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` returns `"{}"` when `m.phase != "in_progress"` or `(m.ticks == 0 and m.pending == ".")`, and `{"v":1,"subscribe":["time.tick:510"],"requests":[]}` while a run is active.

## Build and test

`game/Game.roc` includes 16 inline `expect` tests. From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/rain-diver/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/rain-diver/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rain-diver/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rain-diver/stdio/build.sh
```
