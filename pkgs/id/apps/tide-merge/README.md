# Tide Merge

Light three coastal beacons before the tide runs out. Slide every shell with the arrow keys or WASD. Equal ranks combine into the next rank once per slide. A reef (#) stays put and separates the piles on either side. Build the displayed shell to clear an inlet. Your slides and surge charges carry over to the next chart.

The incoming current alternates among east, south, west and north. Brackets show where the next shell would land on the current board. If the slide fills that square, the current scans forward from its buoy in reading order, wrapping around the chart. X spends a surge to turn the current one quarter before you slide. A slide that changes nothing costs nothing. Lighting a beacon opens a fresh chart instead of spawning another shell.

Use V (or the Difficulty button) before the first move, surge or hint to switch difficulty. The view always shows `GOAL:` (rank to build, beacon, grade pace), `DANGER:` (slides until the tide runs out) and a state-aware `Buttons: [...]` row listing exactly the commands that work right now — directions that would move nothing, Surge with no charges, Difficulty after the start and Hint after three uses are omitted; a finished voyage shows `[Next] [Reset] [Help]`. Button labels work verbatim in the text box and Quake terminal too, any case, brackets optional (`[West]`, `west`, `a`); WASD, arrows words (`north`/`up`/`^`), `surge`/`x`, `difficulty`/`v`, `hint`/`h`, `give up`, `reset`/`restart`, `next` and `help` are the same commands everywhere. Whole words only: `west please` is rejected, and every rejection (unknown command, slide that moves nothing, empty surge, locked difficulty, Next mid-voyage, acting after the end) explains itself in a `Notice:` line and costs nothing.

| Level  | Target ranks | Slides | Surges |
| ------ | ------------ | ------ | ------ |
| Easy   | 3, 4, 5      | 36     | 3      |
| Normal | 3, 4, 5      | 24     | 2      |
| Hard   | 4, 5, 6      | 15     | 1      |

Each merge earns the square of its new rank. The three beacons pay 100, 200 and 300 points. Finish all three for five more points per unused slide. Lighting the last beacon on the last slide counts as a win. A locked board ends the voyage, as does Give Up. Your grade (S/A/B on a win by spare slides, C/D/F on a loss by beacons lit, shown live as a pace projection) drops one step per Hint, at most three hints per voyage — the greedy merge hint is never free.

The seed changes the orientation of the charts, initial current and arriving shells. The Roc world offers the same rules in web, program and stdio. Saves use the encodings in `game/Game.roc`: legacy `T1` for voyage 1 (2-digit seed `00`–`95`, 2-digit difficulty `01`–`03`, then accepted actions — slides, surges, hints, give-up) and additive `T2` for later voyages, which inserts the 2-digit voyage before the tape; malformed or non-canonical snapshots fall back to `init(0)`. Enter `reset` to retry the current seed, difficulty and voyage. `next` after a result starts seed +1 on voyage +1: a win also raises difficulty (capped at Hard) and every later voyage trims one slide from the budget (at most six, never below nine), so voyages keep escalating.

## Platforms and capabilities

Declared in `app.toml`:

- App: `id = "tide-merge"`, `name = "Tide Merge"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"` (`source = "program/"`)
- Route: `/tide-merge` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms (8): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/tide-merge-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`game/Game.roc` implements `wants = |_m| "{}"`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/tide-merge/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 15 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

The expects include button-only win and loss playthroughs to
completion, Next escalation with the `T2` snapshot, legacy `T1`
restore, hint cost/cap, and free explained rejections.

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (Wasm32 8-callback Plaza guest ABI v1: `plaza_*`, `plaza_abi_version() -> 1`), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser Web Wasm ABI v1: `web_*`), and [roc-stdio/README.md](../../examples/roc-stdio/README.md) (stdio host adapter).
- **Platform bindings**:
  - [program/main.roc](program/main.roc) — binds `Game.program` ([game/Game.roc](game/Game.roc), line 24: `{ init, update, view, layout, records, wants, snapshot, restore }`) to [roc-world/platform.roc](../../examples/roc-world/platform.roc).
  - [web/main.roc](web/main.roc) — binds `Game.program` to [roc-web-wasm/platform.roc](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/tide-merge-web.wasm"`).
  - [stdio/main.roc](stdio/main.roc) — binds `Inspect.stdio(Game.program)` (via `id-midway-kit`) to [roc-stdio/platform.roc](../../examples/roc-stdio/platform.roc) and the newline-delimited stdin/stdout Zig host [stdio_host.zig](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Manifest & capability parity ([app.toml](app.toml) vs [game/Game.roc](game/Game.roc))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []`.
  - `wants` (`game/Game.roc:382-383`) returns `"{}"` unconditionally (`wants = |_m| "{}"`) per [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.
