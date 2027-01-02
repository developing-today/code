# Reef Rush

Steer a school of 48 fish with a lure (`+`) around a shrinking reef (`#`) and into four kelp beds, one after another in a seeded order that forces long crossings of the arena. The bed to fill is marked `:` and fed beds `=`. A bed is fed when at least half the school (24 fish) is inside it at the end of a swim.

**GOAL: feed all 4 kelp beds before your swims run out.** Run out with beds unfed and the run is lost; the view warns `DANGER` when 10 or fewer swims remain and `DANGER: CRITICAL` in the last five.

## Controls

The view's `Buttons:` row is state-aware and verbatim: before play `[Up] [Down] [Left] [Right] [Swim] [Surge] [Hint] [Level] [Reset]`, during play the same without `[Level]`, and after a win or loss only `[Retry] [Next] [Level] [Reset]` — no dead buttons are offered. The text box and terminal drive the same commands: WASD or Up/Down/Left/Right (also north/south/west/east) move the lure one square, X/Swim swims, C/Surge surges, H/Hint hints, V/Level picks difficulty, R/Retry retries, N/Next takes the next reef, and Reset restarts. Capitalization does not matter (`Swim`, `SWIM` and `swim` are the same); words are normalized to single tape letters before recording, so snapshots stay canonical. Unknown commands, bumping the lure into the edge, and locked commands (Level mid-run, Retry/Next before the run ends) are refused with an `ERROR:` notice and zero state change; successful actions report with a `NOTICE:` prefix.

X/Swim is ten simulation ticks in which every fish is pulled one unit toward the lure, on top of its schooling and reef-avoidance steering, at a top speed of 6. C/Surge is twenty ticks at double lure pull for two swims of budget — for dragging a scattered school across the arena. Each board square is 50 by 100 units of the 1000 by 1000 wrapping arena and shows how many fish are in it (`*` for ten or more).

H/Hint names the next bed's centre square, how many fish are already in the bed, and whether to Swim or Surge from that visible count. Hints are limited to three per run and cost swims — 1 plus one per bed already fed — so a late hint in a tight run can lose it.

V/Level before play (and after a win or loss) cycles Easy (72 swims), Normal (56) and Hard (44). After a win or loss, Retry restarts the same seed and difficulty, Next moves to the next seed at the same difficulty, Level changes difficulty on the same seed, and Reset restarts the current seed and difficulty at any time — setup is never dropped.

## Scoring and saves

Beds score more as the run deepens: 100, 150, 200 and 250 for the first through fourth bed, plus 10 per swim left on a win. A finished run also grades S-F (a win on the share of the swim budget spared, a loss on beds fed; no grade mid-run). Nothing repeatable scores and points never carry across Retry/Next/Reset, so the total cannot be farmed. The school, the bed order and every tick come from the seed, so the same inputs always replay the same way. Saves use the legacy `RR1` header plus a tape of canonical letters (legacy `w`/`a`/`s`/`d`/`x`/`c` unchanged, `h` for hint is additive) and replay at most 400 inputs; rejected input is never recorded.

## Simulation core

`game/Game.roc` also holds the deterministic, integer-state simulation core for schooling agents around a shrinking reef: seeded initialization, explicit manual stepping (`step`, `replay`), a deterministic state checksum (`state_hash`, shown in the result record), and a neighborhood-steering oracle. Sampled steering results for selected agents in a seeded 4096-agent state are compared against an independent all-pairs neighborhood scan. The game's lure steering wraps that core without changing `step`.

Adapters (`app.toml` declares `id = "reef-rush"`, `name = "Reef Rush"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/reef-rush"`, and all 8 platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`, with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"`, and 36 inline `expect` tests in `game/Game.roc`): `program/` (`roc-world`), `web/` (`roc-web-wasm`, `web/reef-rush-web.wasm`), and `stdio/` (`roc-stdio` line play).

## Build & Test

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/reef-rush/game/main.roc  # 36 inline expect checks in game/Game.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/reef-rush && bash program/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/reef-rush && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/reef-rush && bash stdio/build.sh'
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)` via `id-midway-kit`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `app.toml` declares `purity = "pure"` and
  `permissions = []`, matching `game/Game.roc:437-438` (`wants = |_m| "{}"`,
  wired into `Game.program` at `game/Game.roc:38`) per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  — no host capability requests or runtime subscriptions.

## Manifest Drift Audit

- **Audited at:** `28f59c3902f5ab4ebfa5d6906226880b19cad5e1` (`2027-01-01T11:54:19Z` / `2027-01-01T05:54:19-06:00`, model `Gemini`)
- **Manifest check:** `app.toml` matches `game/Game.roc` (`wants = |_m| "{}"` at lines 436–437, `Game.program` at line 37, `purity = "pure"`, `permissions = []`).
- **Doc fixes:** Updated stale inline `expect` count (`35` -> `36`) in both manifest summary and build command comment.
