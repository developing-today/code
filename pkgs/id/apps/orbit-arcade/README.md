# Gravity Gunner

An orbital shooter with no direct steering. Three rings circle a central mass, each split into 24 sectors, and everything on a ring orbits with it: ring 1 moves three sectors a beat, ring 2 two and ring 3 one. Destroy all six satellites (`o`) within 100 beats.

`w` burns outward and `s` burns inward (uppercase `W`/`S`/`X`/`V` are aliases, recorded canonically), moving your ship (`A`) to the next ring at the same sector for one unit of fuel out of 12. Because inner rings run faster, changing rings is how you catch up with a satellite or let it come round to you. `x` fires a shot (`-`) that follows your ring at four sectors a beat for four beats, so it curves with the orbit. Only one shot flies at a time.

Debris (`*`) orbits the wrong way, one sector a beat. A shot clears it; meeting it costs one of three hull points. `v` before play picks Easy, Normal or Hard with one, two or three pieces of debris; mid-play it is a loud `ERROR` with no state change, as is any junk or dead command (burning at the ring edge or on a dry tank, firing while a shot flies, acting while paused or after the run ends).

Each satellite earns 100 points and each piece of debris cleared earns 20; both salvage +1 fuel (tank caps at 12), so a dry tank is never a soft-lock. A win adds 200, 2 per unused beat, 10 per unit of fuel left and 50 per hull point. The total is scaled by level (Easy half, Normal as-is, Hard 1.5x) so farming Easy cannot match Hard, and the view shows `GOAL` / `DANGER` / `SCORE` / `GRADE` (S/A/B require a win at 1150/1000/800 pts; a loss grades at most C). Debris and salvage are finite, so fuel/hull/wreck farming is bounded by the sky.

The last row is a state-aware `Buttons:` row showing only live commands as their exact typed tokens — e.g. `Buttons: [w]  [s]  [x]  [v]  [pause]  [reset]  [help]` before play, dropping `[v]` once play starts, `[x]` while a shot flies, `[w]`/`[s]` at the ring edge or on a dry tank, and becoming `[resume]  [reset]  [help]` while paused, `[n]  [reset]  [help]` after a win and `[e]  [reset]  [help]` after a loss — tap/click geometry is derived from the same token list the view renders. Your first burn or shot starts the clock. `p`/`P` toggles pause (`pause`/`resume` set it explicitly; pause is free and freezes the clock) and `help`/`?` toggles controls help without moving the Buttons row. Winning escalates with `n` (same sky one level harder, or a fresh Hard sky, +50 pts per streak step); losing eases with `e` (same sky one level easier, or a fresh Easy sky). `reset` reshuffles to the next seed at the same level instead of replaying the identical sky; reset and ease each add one debt (-25 pts, capped at 20) so memorising a layout or cycling seeds for an easy one is never free. Every beat runs four fixed sub-steps, so the same seed and inputs always replay the same way; `snapshot` / `restore` use `Tape.write` / `Tape.replay` over 90 seeds, 3 levels, and a 400-input budget (beats included), preserving legacy `OA1` (unpaused) / `OA2` (paused `in_progress`) tapes and using `OA3` / `OA4` for runs carrying reset debt or a win streak as an `r`/`n` tape prefix (meta after gameplay, mixed `r`/`n`, meta smuggled into `OA1`/`OA2`, meta-free `OA3`/`OA4`, and malformed or non-`in_progress` paused saves all fall back to `init(0)`). In the terminal, enter `tick` for one beat.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/orbit-arcade/app.toml` (`id = "orbit-arcade"`, `name = "Gravity Gunner"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "shooter"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/orbit-arcade"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/orbit-arcade-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` calls `RocCap.beat_subscription(started(m) and m.phase == "in_progress" and !m.paused, 500)` for a 500 ms beat after the first burn/shot while `in_progress` and unpaused)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (`Game.program` exports `init`, `update`, `view`, `layout`, `records` via `Record.completion` with `kills`/`wrecks`/`hull`/`fuel`/`beats`/`debt`/`streak`, `wants`, `snapshot`, and `restore`; 37 `expect` checks via `nix develop ./pkgs/id --command roc test pkgs/id/apps/orbit-arcade/game/main.roc`)

Run tests and platform builds from the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/orbit-arcade/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/orbit-arcade/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orbit-arcade/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orbit-arcade/stdio/build.sh
```

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (native `roc-world` host ABI) and [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI).
- **Platform bindings**:
  - `program/main.roc` — binds `Game.program` to the `roc-world` platform.
  - `web/main.roc` — binds `Game.program` to the `roc-web-wasm` platform (`wasm_bundle = "web/orbit-arcade-web.wasm"`).
  - `stdio/main.roc` — binds `Inspect.stdio(Game.program)` to the [`roc-stdio`](../../examples/roc-stdio/README.md) platform.
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "impure"`, `permissions = ["time.tick"]`.
  - `wants` (`game/Game.roc:396-397`) calls `RocCap.beat_subscription(started(m) and m.phase == "in_progress" and !m.paused, 500)` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), emitting `time.tick:500` when active and `"{}"` otherwise — matching `purity = "impure"` and `permissions = ["time.tick"]` with zero runtime ABI drift.
- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) (`purity = "impure"`, `permissions = ["time.tick"]`, matching `wants` at `game/Game.roc:396-397` and 37 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

### Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/orbit-arcade/app.toml`, `game/Game.roc` (761 lines, 37 inline `expect` checks at `L522-761`), and platform build scripts (`base_sha` `64b3b218a72b36d1a400b927aca289359f1d7169`, 0 code-level drift):

| Manifest field (`app.toml`)                 | Declared value                           | Verified source / artifact                                                                                  |
| ------------------------------------------- | ---------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `[app] id`                                  | `"orbit-arcade"`                         | `game/Game.roc:441` (`app_id: "orbit-arcade"` in `records`)                                                 |
| `[app] name` / `version`                    | `"Gravity Gunner"` / `"0.1.0"`           | `game/Game.roc:441` (`title: "Gravity Gunner"`) & manifest metadata                                         |
| `[app] primary_genre` / `genres`            | `"arcade"` / `["arcade", "shooter"]`     | Beat-driven orbital arcade shooter                                                                          |
| `[program] kind` / `source`                 | `"roc-world"` / `"program/"`             | `program/main.roc:10` (`Game.program`, `game/Game.roc:45`) & `program/build.sh` (`scripts/build-midway.sh`) |
| `[interfaces.web] mode` / `route`           | `"adapter"` / `"/orbit-arcade"`          | `web/main.roc:10` (`Game.program`) & `web/build.sh`                                                         |
| `[platforms] supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio` | `program/main.roc`, `web/main.roc`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`)                     |
| `[platforms] default_surface` / `line_mode` | `"text"` / `true`                        | `game/Game.roc:436-437` (`layout`) & `stdio/build.sh`                                                       |
| `[platforms] wasm_bundle`                   | `"web/orbit-arcade-web.wasm"`            | `web/build.sh` (`scripts/build-midway.sh`)                                                                  |
| `[platforms] purity` / `permissions`        | `"impure"` / `["time.tick"]`             | `game/Game.roc:396-397` (`RocCap.beat_subscription(..., 500)` -> `time.tick:500`)                           |
