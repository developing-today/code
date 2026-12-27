# Tide Merge

Light three coastal beacons before the tide runs out. Slide every shell with the arrow keys or WASD. Equal ranks combine into the next rank once per slide. A reef (#) stays put and separates the piles on either side. Build the displayed shell to clear an inlet. Your slides and surge charges carry over to the next chart.

The incoming current alternates among east, south, west and north. Brackets show where the next shell would land on the current board. If the slide fills that square, the current scans forward from its buoy in reading order, wrapping around the chart. X spends a surge to turn the current one quarter before you slide. A slide that changes nothing costs nothing. Lighting a beacon opens a fresh chart instead of spawning another shell.

Use V before the first move or surge to switch difficulty.

| Level  | Target ranks | Slides | Surges |
| ------ | ------------ | ------ | ------ |
| Easy   | 3, 4, 5      | 36     | 3      |
| Normal | 3, 4, 5      | 24     | 2      |
| Hard   | 4, 5, 6      | 15     | 1      |

Each merge earns the square of its new rank. The three beacons pay 100, 200 and 300 points. Finish all three for five more points per unused slide. Lighting the last beacon on the last slide counts as a win. A locked board ends the voyage.

The seed changes the orientation of the charts, initial current and arriving shells. The Roc world offers the same rules in web, program and stdio. Saves use the `T1` encoding in `game/Game.roc` (6 to 45 UTF-8 bytes: 2-digit seed `00`–`95`, 2-digit difficulty `01`–`03`, and accepted actions; malformed or non-canonical snapshots fall back to `init(0)`). Enter `reset` to retry the current seed at normal difficulty.

## Platforms and capabilities

Declared in `app.toml`:

- Route: `/tide-merge` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms (8): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/tide-merge-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `{"v":1,"subscribe":[],"requests":[]}`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/tide-merge/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 11 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Word/button aliases (`north`/`south`/`west`/`east`, `surge`, `difficulty`)
canonicalise to the tape keys; `reset` keeps the chosen difficulty,
`next` starts a new voyage after a result, and the view shows a merge
hint, a low-slides DANGER warning, and a declared button row.
