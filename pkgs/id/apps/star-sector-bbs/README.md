# Star Sector BBS

A Trade Wars 2002-inspired sector-trading BBS door game built in pure, deterministic Roc.
Wraps three zero-dependency packages:

- [`id-star-sector`](../../packages/id-star-sector/package.roc) — Core triangle (`Sol Hub`, `Ceres Mine`, `Eden Garden`) pricing, fuel costs, `Sector.milestone`, and `Sector.replay_ledger` verification.
- [`id-economy`](../../packages/id-economy/package.roc) — Conserved `Currency.Bank` integer ledger (`CR`) across `pilot`, `savings`, `market`, `stardock`, and `treasury` accounts with zero post-init mints or burns (`Currency.conserved`).
- [`id-social`](../../packages/id-social/package.roc) — Pilot handle validation (`Identity.validate_handle`) and global subspace comms (`Chat.post` with bounded retention and rate limits).

## Controls

| Command                            | Alias                   | Turns | Description                                                                                                                                  |
| ---------------------------------- | ----------------------- | ----- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `warp <sector>`                    | `w`, `jump`, `go`       | 1     | Warp along a direct lane (`1..12`), consuming fuel and checking hazards/beacons                                                              |
| `buy <good> <qty>`                 | `b`                     | 1     | Buy `ore`, `organics` (`food`), or `equipment` (`eq`)                                                                                        |
| `sell <good> <qty>`                | `s`                     | 1     | Sell cargo aboard at the current port's bid price                                                                                            |
| `market`                           | `mkt`, `prices`, `port` | 0     | Show current port prices (raw quotes only)                                                                                                   |
| `scan`                             | `sc`                    | 0     | Long-range scan of adjacent sector quotes (raw bids only)                                                                                    |
| `map`                              | `m`                     | 0     | Full 12-sector ASCII constellation map and shortcut lane note                                                                                |
| `route <sector>`                   | `r`                     | 0     | Shortest BFS warp path and total fuel estimate                                                                                               |
| `refuel [qty]`                     | `fuel`                  | 1     | Refill fuel tank (defaults to full tank)                                                                                                     |
| `repair [hp]`                      | `rep`                   | 1     | Repair hull (`2 CR/HP` at Stardock S4, `3 CR/HP` elsewhere)                                                                                  |
| `upgrade <part>`                   | `up`                    | 1     | Upgrade `cargo`, `hull`, `engine`, or `shields` (`L1..L5`; base cost at S4, +25% remote)                                                     |
| `bank [deposit \| withdraw <amt>]` | —                       | 0     | Galactic Bank savings with 0.25%/day interest (conserved from `treasury`); contract goal due by the level deadline or the charter is revoked |
| `callsign <name>`                  | `nick`                  | 0     | Change pilot handle (validated by `Identity.validate_handle`)                                                                                |
| `say <msg>`                        | `chat`                  | 0     | Post to Global subspace comms (`Chat.post`)                                                                                                  |
| `nextday`                          | `day`                   | 0     | Advance day, refresh 24 turns, pay savings interest, drift markets                                                                           |
| `status`                           | `st`                    | 0     | Ship upgrade levels, bank, core replay stats, recent comms & log                                                                             |
| `hint`                             | —                       | 0     | Concrete best move; 50 CR fee, max 3 per contract, unpaid fee becomes hint debt                                                              |
| `next`                             | —                       | 0     | Won: harder contract (goal +1500, deadline -1 day). Lost: retry same level, seed+1                                                           |
| `graph`                            | —                       | 0     | Emit newline-delimited `id.star-sector-bbs/v1:...` graph triples                                                                             |
| `legend`                           | —                       | 0     | Display map & symbol legend                                                                                                                  |
| `help`                             | `?`                     | 0     | Display concise command reference                                                                                                            |
| `records`                          | —                       | 0     | Toggle JSON records output (`stdio_program` / `view`)                                                                                        |
| `reset`                            | —                       | 0     | Fresh ship, same seed/level; keeps callsign, hint count, and hint debt                                                                       |

## Sector Map Legend

| Symbol | Sector Type           | Notes                                                                         |
| ------ | --------------------- | ----------------------------------------------------------------------------- |
| `@`    | Ship location         | Current sector marker on `map`                                                |
| `H`    | Sol Hub (`S1`)        | Core starport (`Sector.Port.Hub`), safe launch zone                           |
| `M`    | Ceres Mine (`S2`)     | Core mining port (`Sector.Port.Mine`)                                         |
| `G`    | Eden Garden (`S3`)    | Core agri port (`Sector.Port.Garden`)                                         |
| `D`    | Terra Stardock (`S4`) | Discount ship upgrades (`200 * level`) and repairs (`2 CR/HP`)                |
| `$`    | Frontier Trade Port   | `S5` Valkyrie, `S7` Ironclad, `S8` Verdant, `S10` Orion                       |
| `*`    | Asteroid Belt         | `S6` Kestrel Drift, `S11` Redline Belt (hazard + salvage beacon)              |
| `!`    | Rival Patrol Zone     | `S9` Saffron Nebula, `S12` Apex Terminus (skirmish risk + high beacon bounty) |

Every non-zero seed deterministically adds a rim shortcut lane, adjusts hazard/beacon rolls, and drifts daily market quotes while keeping all 12 sectors connected and strictly enforcing `sell < buy` at every port.

## Progression

Every view carries a `GOAL:` line (level, score/goal, deadline day, grade,
hints used, hint debt), a `DANGER:` line (`none` when safe), and a verbatim
state-aware `Buttons:` row: each label is a typed command that works right
now, and the text box / Quake terminal drive the same commands. Invalid
input (extra words, unknown commands, non-canonical numbers) is rejected
with an `ERROR:` notice and consumes nothing.

- **Score** is net worth minus hint debt. Level 1 asks for 2,500 CR score by
  day 14; winning unlocks `next`, which raises the goal by 1,500 CR and
  tightens the deadline by a day (floor: day 8). Losing (hull breach or
  deadline) retries the same level on seed+1. Grades run S/A/B/C on a win
  (speed and hint use) and F on a loss.
- **Hints** name a concrete move but cost 50 CR, cap at 3 per contract, and
  any unpaid part becomes hint debt that survives `reset` and `next`.
  Market/scan show raw quotes only; working out the spread is the game.
- Prices drift by seed and day, lanes/hazards/beacons vary by seed, and every
  port keeps `sell < buy`, so same-port churn and interest spam cannot farm
  the goal. Compare bids across neighboring ports, mind fuel/hull, and use
  the stardock discount when it is worth the detour.

Ranks: `Deckhand` (`<1000`), `Courier` (`>=1000`), `Free Trader` (`>=2500`), `Syndicate Captain` (`>=5000`), `Sector Mogul` (`>=10000`).

## Multi-Host BBS Fit & Manifest

All views are pure ASCII, <= 76 columns wide, line-mode friendly, and require zero host clocks, RNG, or network calls. Declared in `app.toml`:

- `[app]`: `id = "star-sector-bbs"`, `name = "Star Sector BBS"`, `version = "0.1.0"`, `primary_genre = "bbs-door"`, `genres = ["bbs-door", "economy", "strategy"]`
- `[program]` & `[interfaces.web]`: `kind = "roc-world"`, `source = "program/"`, `mode = "adapter"`, `route = "/star-sector-bbs"`
- Surface & bundle: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/star-sector-bbs-web.wasm"`
- Purity & permissions: `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`game/Game.roc:1780-1781` returns `wants = |_m| "{}"` — see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) — with zero runtime host subscriptions or capability requests; graph triples are emitted passively in `records` under `graph_records` and via the `graph` view — note the manifest contract tension between `purity = "pure"` + non-empty `permissions` and empty `wants`)
- Supported platforms (8): `roc-world` (`program/main.roc`, `program/build.sh`), `roc-web-wasm` (`web/main.roc`, `web/build.sh`), `roc-stdio` (`stdio/main.roc`, `stdio/build.sh`), and text/BBS surfaces (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). All three `build.sh` scripts delegate to `pkgs/id/scripts/build-midway.sh`.

## Export Schemas

### `records` JSON

Emitted by `Game.program.records` and via the `"records"` toggle in `Game.stdio_program`:

- `app_result`: `{ "app_id": "star-sector-bbs", "result_kind": "score", "players": ["p1"], "score": <net_worth>, "outcome": <phase>, "summary": <str> }`
- `conserved`: boolean from `Currency.conserved(bank)`
- `market`: current sector quotes (`sector`, `name`, `fuel_price`, `ore`/`organics`/`equipment` `{ buy, sell }`)
- `day`, `turns_left`, `net_worth`, `credits`, `savings`, `sector`, `fuel`, `max_fuel`, `hull`, `max_hull`, `cargo_used`, `cargo_cap`, `rank`, `contract_met`, `callsign`, `warps`, `trades`, `chat_count`, `core_milestone`, `core_replay_ok`, `level`, `goal`, `deadline_day`, `score`, `grade`, `hints_used`, `hint_debt` (app_result `score` is net worth minus hint debt)
- `graph_records`: array of `id.star-sector-bbs/v1:...` triples (trade history retains up to `max_trade_history = 24` entries; ship log retains `max_log_entries = 8` entries)

### Graph Triples (`graph` view)

- `id.star-sector-bbs/v1:sector:<id>|kind=<kind>|name=<name>`
- `id.star-sector-bbs/v1:port:<id>|fuel=<p>|ore=<b>/<s>|org=<b>/<s>|eq=<b>/<s>`
- `id.star-sector-bbs/v1:route:<a>-<b>|fuel=<cost>`
- `id.star-sector-bbs/v1:trade:<n>|day=<d>|s=<id>|<buy|sell>=<qty>x<good>|total=<cr>`

### Canonical Snapshot (`SS1:...`)

- Format: `SS1:<seed>:<pct_encoded_cmd1>;<pct_encoded_cmd2>;...`, plus an additive final `~<level>.<hints>.<debt>.<callsign>` segment after `reset`/`next` compaction carries the run base. Legacy snapshots without the segment still restore at level-1 defaults.
- Only accepted state-changing commands (including paid `hint`s) are stored; `;`, `%`, `\n`, and `\r` are percent-encoded.
- `restore` validates the `SS1:` prefix, canonical 1–6 digit decimal `seed` (`< 1000000`), percent-escapes, bounded tape length/segment size, bounded base-meta ranges (level/hints/debt/callsign), and canonical replay equality (`snapshot(replayed) == s`), falling back to `init(0)` on any malformed or forged input.

## Verification

From the repository root (`game/Game.roc` defines 46 inline `expect` tests; `program/build.sh`, `web/build.sh`, and `stdio/build.sh` all delegate to `pkgs/id/scripts/build-midway.sh`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/star-sector-bbs/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/star-sector-bbs/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/star-sector-bbs/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/star-sector-bbs/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/star-sector-bbs/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/star-sector-bbs/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/star-sector-bbs/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app star-sector-bbs
```

## Verified Seed-0 Run

Executed via `roc run pkgs/id/apps/star-sector-bbs/stdio/main.roc`:

```text
+--------------------------------------------------------------------------+
| STAR SECTOR BBS | Day  1 | Turns 24/24 | @rookie-pilot  | Ledger:OK      |
| S 1 Sol Hub          [H] | Rank: Deckhand          | NW:     400 CR      |
| CR:   400 Bank:     0 Fuel:30/30 Hull:100/100 Hold: 0/20                 |
+--------------------------------------------------------------------------+
WARP LINKS: S2[M] Ceres Mine | S3[G] Eden Garden | S4[D] Terra Stardock | S5[$] Valkyrie Outpost
MARKET @ S1 Sol Hub  (Fuel: 2 CR/u | Warp cost: 3 fuel)
  Commodity    Buy(Ask)  Sell(Bid)  Cargo
  -----------  --------  ---------  -----
  ore                30         25      0
  organics           35         30      0
  equipment          58         52      0
COMMS <trader-vega> Markets drift daily. Compare port bids before you haul.
GOAL: level 1 score 400/2500 CR by day 14 (day 1) grade - hints 0/3 debt 0 CR
DANGER: none
>> Docked at Sol Hub [S1]. Reach 2500 CR score by day 14. Type help.
Buttons: warp 2 | warp 3 | warp 4 | warp 5 | buy ore 1 | market | scan
Buttons: map | status | hint | bank | help
```

Command sequence: `warp 2`, `buy ore 20`, `warp 3`, `sell ore 20`, `buy organics 20`, `warp 1`, `sell organics 20`, `records` (abridged excerpt; the actual JSON emits the full `graph_records` array of 53 triples rather than a count field):

```json
{
  "day": 1,
  "turns_left": 17,
  "net_worth": 1300,
  "credits": 1300,
  "sector": 1,
  "rank": "Courier",
  "conserved": true,
  "trades": 4,
  "warps": 3,
  "core_replay_ok": true,
  "graph_records": ["... 53 id.star-sector-bbs/v1 triples ..."],
  "app_result": {
    "app_id": "star-sector-bbs",
    "result_kind": "score",
    "players": ["p1"],
    "score": 1300,
    "outcome": "in_progress",
    "summary": "Star Sector BBS Day 1, Courier, 1300 CR net worth"
  }
}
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
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:1780-1781` (checked by the
  inline `expect` at `game/Game.roc:2338`) returns `wants = |_m| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  while `app.toml` declares `purity = "pure"` alongside
  `permissions = ["graph", "graph.read"]` (`Game.program` at `game/Game.roc:112-122`,
  `Game.stdio_program` at `game/Game.roc:124-129`, 46 inline `expect` checks).

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T18:23:27Z` (`2027-01-01T12:23:27-06:00`)
- **Base commit:** `c3437956318d2691962e25240f32fc2e5fdd1e0f`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T18:23:27Z|2027-01-01T12:23:27-06:00`
- **Manifest status:** Manifest tension flagged in `EXPOSITION.md` and `PROPOSED_ISSUES.md`: `app.toml:22-23` declares `purity = "pure"` alongside `permissions = ["graph", "graph.read"]`, while `game/Game.roc:1780-1781` unconditionally returns `wants = |_m| "{}"` and emits `id.star-sector-bbs/v1:...` triples passively inside `records` (`graph_records`).
- **Verified manifest fields:** `id = "star-sector-bbs"`, `version = "0.1.0"`, `primary_genre = "bbs-door"`, `genres = ["bbs-door", "economy", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/star-sector-bbs"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/star-sector-bbs-web.wasm"`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`.
- **Static source verification:** 46 inline `expect` declarations in `game/Game.roc`; `wants` at lines `1780-1781` matches `wants = |_m| "{}"`. Not compiled by producer (`compiled_by_producer: false`).
