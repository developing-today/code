# Epidemic Grid

An SIR outbreak sandbox. Every square of the grid holds one person, who is susceptible (`o`), infected (`*`) or recovered (`.`). Set three knobs, place patient zero, and watch the outbreak run.

Each tick, in fixed square order:

1. **Mobility:** each person has a mobility chance to swap places with a random neighbour.
2. **Spread:** a susceptible person with k infected neighbours catches it with chance k times the transmission, capped at certain.
3. **Recovery:** an infected person recovers after the recovery number of ticks and stays immune.

Every draw comes from one Park-Miller stream on the seed, so the same seed, knobs and patient zero always give the same outbreak. The chart under the grid stacks the compartments over time: infected `#` from the bottom, recovered `.` from the top, and susceptible left blank. Past 32 ticks each column covers a group of ticks.

## Play

Goal: end the outbreak with at least three quarters of the town never infected. That is a **WIN**, graded S/A/B/C by how many were untouched; finishing short of the goal, or still spreading at tick 500, is a **LOSE**. Grades A and S also need challenge 7 or more (transmission + mobility + recovery steps; the default knobs sum to 7), so turning transmission to 0% wins at most a B. The view shows the goal, grade, challenge, a `DANGER` warning when over a quarter of the town is sick or the goal is already out of reach, and a contextual hint line.

Commands are case-insensitive, and the button row `[Up] [Left] [Down] [Right] [Place] [Step] [Run] [Hint] [Undo] [Next] [Reset]` sends exactly those words.

- `W` `A` `S` `D` (or `up`/`left`/`down`/`right`, `^` `<` `v` `>`, `north`/`west`/`south`/`east`): move the cursor (`>`). `X` (or `place`/`enter`/`space`/`infect`): make the person under it patient zero, or take that back. Bumping the edge of town says so.
- `T` (`transmission`): transmission 0% to 90% per infected neighbour. `R` (`recovery`): recovery 1 to 9 ticks. `M` (`mobility`): mobility 0% to 90%. Each key steps its knob and wraps round.
- `N` (`step`/`tick`): step one tick. `G` (`run`/`go`): run until nobody is infected. Both refuse, with a notice, until patient zero is placed.
- `V` (`size`): before any setup key, change the size. Small is 12 by 8, Medium 16 by 10 and Large 20 by 12. Once setup starts, `V` is the down-arrow glyph and `size` is refused with a notice.
- `Hint` (`H`/`help`/`?`): show the contextual hint as the notice. `Undo` (`Z`): take back the last setup key. `Reset` (`restart`): before the run, clear setup (same seed and size); once ticks have run, return to your exact setup — knobs, cursor and patient zero — for a rematch. `Next` (`rematch`): after the outbreak ends, deal the next seed with the same setup and one knob harder (transmission first, then mobility, then recovery, capped at the top so it never wraps easier).

The knobs, cursor and patient zero are fixed once the first tick runs; trying to change them, pressing `Next` early, undoing after the run, or sending an unknown command all show a rejection notice instead of failing silently. When the outbreak ends, everyone it never reached scores 10. Saves hold the seed, the size and the input tape, at most 600 keys, and restore replays them; rejection and hint marks are tape keys, so a restored save shows the same notice, and older saves replay unchanged. The tape's last slot is reserved so `G` can always finish a run: at 599 keys the view warns that only `G`, `Undo` and `Reset` still help.

## Test

`game/Game.roc` contains 24 inline `expect` checks:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/epidemic-grid/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/epidemic-grid/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/epidemic-grid/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/epidemic-grid/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/epidemic-grid/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/epidemic-grid/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/epidemic-grid/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/epidemic-grid/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/epidemic-grid/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app epidemic-grid
```

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and verified against `game/Game.roc` and the platform adapters:

- **Identity & genres:** `id = "epidemic-grid"`, `name = "Epidemic Grid"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/epidemic-grid"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/epidemic-grid-web.wasm"`
- **Plaza ABI v1 (`program/main.roc`, `roc-world`):** Targets [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`, wired to the 8 callbacks `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) via [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = Game.program`.
- **Web Wasm ABI v1 (`web/main.roc`, `roc-web-wasm`):** Targets [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports `web_error_ptr` / `web_error_len`) via [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = Game.program`.
- **Native stdio (`stdio/main.roc`, `roc-stdio`):** Targets the native `x64musl` and `arm64musl` 3-callback stdio platform in [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)), with `program = Inspect.stdio(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc).
- **Purity, permissions & `wants` protocol:** `app.toml:22-23` declares `purity = "pure"`, `permissions = []` (`wants = |_m| "{}"` at `game/Game.roc:382-383` issues no subscriptions or capability requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol); 24 inline `expect` checks). `snapshot`/`restore` (`game/Game.roc:509`–`513`) encode `EG1` `utf8-text-v1` tape checkpoints.

Lane SF: goal (keep 3/4 of the town untouched) with S/A/B/C grade, DANGER warning when over a quarter are sick, setup `undo`, `next` after the outbreak deals seed+1 at the same size, arrow/place/step/run word aliases, `[Up] [Left] [Down] [Right] [Place] [Step] [Run] [Undo] [Next] [Reset]` button row.

Lane WG (arcade-quarter second pass): commands are case-insensitive so button labels and uppercase hint keys work as written, with word aliases for every knob and action; WIN/LOSE is declared with the goal, grade and challenge (A/S need challenge 7+, called-off outbreaks grade C), DANGER also fires when the goal is out of reach, and a contextual hint line plus `[Hint]` button advise each phase; every refusal (no patient zero, locked setup, finished game, edge bump, early `Next`, empty/late `Undo`, late `size`, unknown command) shows a notice recorded as a tape mark so snapshots restore it and legacy saves replay unchanged; `Reset` after the run restores the exact setup for a rematch and `Next` keeps the setup on the next seed with one knob harder; the tape reserves its last slot for `G` so a long setup cannot strand a run. Records add `win` and `challenge`.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

## Manifest Drift Audit

Verified line-by-line against [`app.toml`](app.toml) (`app.toml:1-23`) and Roc sources at commit `077336ac6d31`:

- **Identity & routing:** `id = "epidemic-grid"`, `name = "Epidemic Grid"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/epidemic-grid"`, `wasm_bundle = "web/epidemic-grid-web.wasm"`.
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
- **Purity, wants & tests:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`) match `wants = |_m| "{}"` (`game/Game.roc:382-383`) with zero host capability requests, `snapshot`/`restore` at `game/Game.roc:509-513`, and `24` inline `expect` assertions (`game/Game.roc:517-601`); `program/main.roc:10`, `web/main.roc:10`, and `stdio/main.roc:12` bind `Game.program` (`game/Game.roc:49`) with zero code-level manifest drift.
