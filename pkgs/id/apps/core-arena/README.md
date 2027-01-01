# Core Arena

Programmable Bot-Wars & Network Intrusion Arena inspired by Core War, Screeps,
Hacknet, and EXAPUNKS. Program a compact bot script, deploy it into a `13x9`
firewalled grid with three contested network relay nodes, fight five
progressive AI rival tiers, and inspect simultaneous multi-bot battle replays
and persistent match history.

Built as a pure Roc game targeting `roc-world`, `roc-web-wasm`, `roc-stdio`,
`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`,
using:

- `pkgs/id/packages/id-replay-overlay` (`Overlay.Timeline` & `id.replay-overlay/v1` JSON)
- `pkgs/id/packages/id-roguelike` (`RunHistory.Ledger` & stats / nemesis tracking)

## Arena Legend

| Glyph           | Meaning                                              |
| --------------- | ---------------------------------------------------- |
| `#`             | Firewall wall or server rack pillar                  |
| `.`             | Open packet lane                                     |
| `*`             | Neutral network relay node                           |
| `+`             | Player-captured relay node                           |
| `x`             | Rival-captured relay node                            |
| `@`             | Player bot (unshielded)                              |
| `O`             | Player bot (shield active)                           |
| `R` / `1`–`3`   | Rival AI bot (lower/upper or numbered when multiple) |
| `s`             | Rival AI bot (shield active)                         |
| `^` `v` `<` `>` | In-flight packet projectile (N/S/W/E)                |

## Bot Instruction Set (Deterministic Tick VM)

Each bot runs a cyclic script (up to `16` instructions). On every tick, each
living bot executes the instruction at `pc % len(script)` and increments `pc`.

| Instruction       | Effect                                                                              |
| ----------------- | ----------------------------------------------------------------------------------- |
| `MOVE N\|E\|S\|W` | Move 1 tile if walkable and not occupied by another living bot                      |
| `SCAN`            | Sweep N/E/S/W line-of-sight up to `#`; sets `seen` flag and `seen_dir`              |
| `FIRE N\|E\|S\|W` | Emit a packet projectile 1 tile ahead (2 dmg unshielded, 1 dmg shielded)            |
| `SHIELD`          | Raise firewall barrier for 2 ticks (halves incoming packet damage)                  |
| `HACK`            | Capture a neutral/enemy relay node within Manhattan distance `1` (+2 bonus control) |
| `NOP`             | Hold position for 1 cycle                                                           |
| `IF_SEEN <op>`    | Execute `<op>` (any base instruction) if the bot's `seen` flag is true              |

Relay nodes grant `+1` control point per owned node at the end of every tick.
Matches run up to `40` ticks or until either side is eliminated or hits `25`
control points with a lead.

**Goal / ladder:** win a tier to unlock the next (tiers start locked above
your best clear); `next` after a win advances, after a loss/draw it retries
the same tier, always keeping your script. Beating Tier 5 starts escalating
endless rematches: every Tier 5 win adds `+1` HP to each rival bot (capped
`+10`, kept through `reset`/`rival`, cleared only by `wipe`) and `+50` score
per endless level. The view shows a `GOAL:` line, score, and `DANGER:`/
`CLOSE:` feedback (low HP, empty script, rival near `25` control, late and
behind on control, or you near a control win). Match end shows a `GRADE:`
(S/A/B for wins by speed, remaining HP, and clean play; C draw; D/F loss).

The seed rotates each rival bot's starting program counter, so rival
timing varies by seed; seed `0` is the legacy spawn. Abandoning a live
match (via `reset`, `preset`, `rival`, or a script edit) is a recorded
forfeit in the history ledger with `-25` score debt; resetting an
unstarted or finished arena is free. `hint` gives script-aware tactical
advice, capped at 3 per campaign at `-25` score debt each (debt survives
reset/retry and can zero a score; only `wipe` clears it).

## Commands

Script edits (`prog clear|add|preset|load`, `preset`) reset the arena for
the current tier and say so; the tier, unlocks, history, and endless level
are kept. Extra words are rejected with a usage notice (so `wipe foo` does
not wipe), as are `step 0` / `step 51+`, empty input, and commands
containing `|` (the snapshot separator; explained, never logged). Invalid
or notice-only input (unknown command, usage error, locked tier, `help`,
`prog export`) costs no tick and is kept off the snapshot tape. Input is
canonicalised before logging: case, brackets, aliases, tabs, extra
spaces, leading zeros, and op spellings (`prog add move east` logs as
`prog add MOVE E`) all collapse to one tape form.

- `prog clear` — clear your bot script
- `prog add <op>` — append one instruction (e.g. `prog add IF_SEEN FIRE E`;
  directions also accept `north|east|south|west|up|right|down|left`)
- `prog preset [hunter|fortress|hacker|swarmer]` — load a preset; bare cycles
- `prog load <op1;op2;...>` — import a shareable semicolon-separated script
- `prog export` — display the shareable plain-text script and graph record label
- `preset [name]` — same as `prog preset`; bare `[Preset]` cycles presets
- `rival [1-5]` — switch to an unlocked AI rival tier and reset the arena;
  bare `[Rival]` cycles unlocked tiers (explains itself while Tier 2 is locked)
- `step` / `step <n>` — execute 1 (or `n`, 1–50) simulation ticks
- `run` — execute the battle to completion
- `reset` / `new` — restart the current rival tier keeping script, overlay, and history
- `next` — after match end: win advances a tier (Tier 5 = escalating endless
  rematch), loss/draw retries the same tier; mid-match it explains itself.
  `step`/`run` after match end likewise prompt `[Next]`/`[Reset]`
- `replay` — toggle the simultaneous multi-bot replay overlay view
- `replay tick <n>` — seek the overlay playhead to tick `n`
- `history` — display match ledger summary (win rate, nemesis bot, best clear ticks)
- `arena` — switch back to the live arena view
- `records` — (stdio) print full JSON record (`app_result`, `overlay`, `history`);
  elsewhere it explains that it is stdio-only
- `hint` / `tip` — script-aware tactical hint (max 3, `-25` score debt each;
  free/explained once exhausted or the match is over)
- `help` / `?` — show goal + command summary
- `wipe` — hard reset to `init(seed)` (script, unlocks, history, endless level)

Word aliases: `play|fight|battle|go` = `run`, `turn` = `step`,
`continue|rematch` = `next`, `restart|retry|again` = `reset`,
`script|program|bot` = `prog`, `loadout|build` = `preset`,
`opponent|tier|level|difficulty` = `rival`, `ledger` = `history`,
`board|map` = `arena`, `playback` = `replay`, `commands|menu` = `help`.

Declared buttons are state-aware and send exactly these commands, on a
labelled `Buttons:` row: in-match `[Step] [Run] [Preset] [Reset] [Hint]
[Help]` (plus `[Rival]` once a second tier is unlocked; `[Hint]` drops
off once hints are exhausted), match-over `[Next] [Reset] [Preset]
[Replay] [History] [Help]` (no dead Step/Run), and replay/history views
lead with `[Arena]` and never re-offer their own view. Bracketed and bare
button words parse identically.

## Preset Bot Scripts

Four presets (`hunter` balanced scan-and-fire, `fortress` shield-heavy
turret, `hacker` relay rush, `swarmer` aggressive rapid fire) load with
`preset <name>`; `prog export` shows the loaded script as shareable text
you can edit and reload with `prog load`.

## AI Rival Tiers

1. **Tier 1 — RelayScout** (1 bot, HP 6)
2. **Tier 2 — Gatekeeper** (1 bot, HP 8)
3. **Tier 3 — CipherNode** (2 bots, HP 7 each)
4. **Tier 4 — SentinelPair** (2 bots, HP 9 each)
5. **Tier 5 — ApexCluster** (3 bots, HP 8 each)

## Verification

From the repository root (remote CI is the supported verification path):

```sh
# Run the 60 inline `expect` tests in game/Game.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/core-arena/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/core-arena/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/core-arena/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/core-arena/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app core-arena
```

## Manifest contract (`app.toml`)

- **ID / Version / Genres**: `core-arena` (`0.1.0`) — _Core Arena_ (`primary_genre = "programming"`, `genres = ["programming", "bot-wars", "cybersecurity"]`)
- **Program entrypoint**: `kind = "roc-world"`, `source = "program/"`
- **Web interface**: `mode = "adapter"`, `route = "/core-arena"`, `wasm_bundle = "web/core-arena-web.wasm"`
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & mode**: `default_surface = "text"`, `line_mode = true`
- **Purity & permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]` (note: `game/Game.roc` returns `wants = |_m| "{}"` with zero runtime host subscriptions or capability requests; graph overlay/record labels are serialized passively in `records` — note the manifest contract tension between `purity = "pure"` + non-empty `permissions` and empty `wants`)
- **Snapshots**: `snapshot` / `restore` serialize and replay pipe-delimited `CA1|<seed>[|<cmd>...]` command logs (unchanged format; aliases/buttons/endless level replay from the raw logged lines; `records` JSON additively gains `endless_level`, `grade`, `hints_used`, `forfeits`; new tapes hold canonical commands, legacy tapes with bracketed/aliased/notice-only lines still restore byte-identically, and forged tapes containing `wipe`/`tick`/no-op commands are rejected)

## Build and test

Run the repository-root `nix develop ./pkgs/id --command` commands under [Verification](#verification) above. The program and stdio builds delegate to the shared Midway builder. The browser build uses the same ABI host, a cold Roc build and restricted Binaryen size passes. It checks the original 640 KiB ceiling. The Roc tests compare the snapshot change detector with full state equality across live play, repeated commands, resets and replay navigation.

## Engine Limits, Wants & Manifest

`game/Game.roc` gives the player bot `10` HP (`player_max_hp = 10`), caps scripts at `16` instructions (`max_script_len = 16`), caps matches at `40` ticks (`max_ticks = 40`), clamps `replay tick <n>` to the overlay duration, and returns `"{}"` from `wants` (no live subscriptions or runtime capability requests).

`app.toml` declares app ID `core-arena` (`version = "0.1.0"`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/core-arena` (`mode = "adapter"`, `wasm_bundle = "web/core-arena-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`, and supported platforms `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

Source layout: `game/` (`Game.roc`, `main.roc`), `program/` (`main.roc`, `build.sh`), `stdio/` (`main.roc`, `build.sh`), and `web/` (`main.roc`, `build.sh`).

## Host ABI & Platform Contract

This app binds to the three canonical Roc host platforms via thin entrypoints:

- **Wasm32 Plaza world host (`program/main.roc` -> `Game.program`):** targets [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and conforms to [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`program/build.sh` delegates to `pkgs/id/scripts/build-midway.sh`, compiling `--target=wasm32` to `program/core-arena.wasm` for `roc-world` and adapter-backed `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`).
- **Browser WASM host (`web/main.roc` -> `Game.program`):** targets [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and conforms to [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), emitting `web/core-arena-web.wasm` for route `/core-arena` (`[interfaces.web] mode = "adapter"`).
- **Native stdio host (`stdio/main.roc` -> `Game.stdio_program`):** targets [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and the line-oriented Zig host protocol in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (documented in [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md); `stdio/build.sh` compiles `--target=x64musl` to `stdio/core-arena-stdio`).
- **Capabilities & `wants`:** `game/Game.roc` returns `wants = |_m| "{}"` (checked at `game/Game.roc:2022`) with zero runtime host subscriptions or capability requests (per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), while [`app.toml`](app.toml) lines 22–23 pair `purity = "pure"` with `permissions = ["graph", "graph.read"]` (`default_surface = "text"`, `line_mode = true`; `Game.program` at `game/Game.roc:99-109`, `Game.stdio_program` at `game/Game.roc:111-120`, 60 inline `expect` checks).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `core-arena` Roc Plaza bot-wars app (`pkgs/id/apps/core-arena`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T00:58:23Z` (`origin/main` `2cdaad174836`, producer `Gemini`, capability discrepancy noted below):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                        | Verified source / contract alignment                                                                                                                                                                                                                                                |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "core-arena"`, `name = "Core Arena"`, `version = "0.1.0"`, `primary_genre = "programming"`, `genres = ["programming", "bot-wars", "cybersecurity"]`                                                          | Matches `records` `"app_id":"core-arena"` (`game/Game.roc:1587,1995`) and directory `pkgs/id/apps/core-arena/`.                                                                                                                                                                     |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                        | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:109`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                          |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/core-arena"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/core-arena-web.wasm`.                                                                              |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/core-arena-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `Game.stdio_program` (`game/Game.roc:116`); [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 60 inline `expect` checks (`L1875-2335`).                      |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = ["graph", "graph.read"]`                                                                                                                                                         | **Discrepancy:** `wants = \|_m\| "{}"` (`game/Game.roc:1623-1624`) issues zero host `graph` requests (overlay/record labels are serialized purely in `records`); reconcile `permissions` to `[]` or wire `wants` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md). |
