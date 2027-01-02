# Heirloom Bazaar

A cross-game shared auction house and heirloom gear provenance graph written in pure Roc and built on three shared packages:

- `pkgs/id/packages/id-economy/` (`Currency`, `Auction`, `Trade`) — conserved integer minor-unit `GLD` ledger across `treasury`, `house`, `escrow`, `player`, `merchant_a`, `merchant_b`, and `merchant_c`; timed auction listings with escrow holds, outbid refunds, 2% listing / 5% sale fee basis points, buyouts, and settlement; safe two-phase atomic user-to-user trades with bait-and-switch revision resets.
- `pkgs/id/packages/id-rpg-core/` (`Inventory`, `Npc`) — equipment slots (`Weapon`, `Armor`, `Helm`, `Ring`, `Trinket`, `Tool`), item stat blocks, bounded bag invariants, and merchant reputation tiers.
- `pkgs/id/packages/id-social/` (`Identity`, `Chat`, `Group`) — validated collector/merchant profiles with point-buy stats & badges, Bazaar floor `Trade` chat channel with sliding-window rate limiting, and the public Heirloom Bazaar Guild.

## Multi-Host Fit

Pure, zero-I/O, escape-free line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` + `program/build.sh` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` + `stdio/build.sh` — `roc-stdio` native line-mode host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).
- Zero ANSI escape bytes (`0x1B`) are emitted; every rendered line fits within 78 columns.

## Manifest & Capabilities

`app.toml` declares app ID `heirloom-bazaar` (`name = "Heirloom Bazaar"`, `version = "0.1.0"`, `primary_genre = "economy"`, `genres = ["economy", "auction", "rpg", "social"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/heirloom-bazaar` (`mode = "adapter"`, `wasm_bundle = "web/heirloom-bazaar-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = ["graph", "graph.read"]` across all 8 declared platforms.

`game/Game.roc:1918-1919` returns `"{}"` from `wants` (`wants = |_m| "{}"` — no host subscriptions or capability requests; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), `layout` delegates directly to `view`, and the module carries 42 inline `expect` checks.

## Economy & Accounts

Conserved `GLD` supply (`1,000,000 GLD` total minted at initialization):

| Account      | Role                             | Initial Balance |
| ------------ | -------------------------------- | --------------: |
| `treasury`   | Central reserve                  |   `997,700 GLD` |
| `house`      | Auction fees (2% list / 5% sale) |         `0 GLD` |
| `escrow`     | Active auction bid holds         |         `0 GLD` |
| `player`     | Collector (`@collector`)         |       `500 GLD` |
| `merchant_a` | Veyra Relic Broker (`@veyra`)    |       `600 GLD` |
| `merchant_b` | Kaelen Ironforge (`@kaelen`)     |       `600 GLD` |
| `merchant_c` | Sable Moonveil (`@sable`)        |       `600 GLD` |

## Controls

Season goal: reach `3000g` net worth by day 30 (win), otherwise the season is lost after day 30. Every view header shows the live goal line — worth, gold still to go, score, and days left — switching to a `DANGER …d left!` warning in the final 4 days and to a `[next] seed <n> bazaar` line once the season ends. The main view ends with the button row `[market] [inv] [bid] [list] [trade] [hint] [nextday] [help] [next]` (78 columns).

| Command                                 | Effect                                                                                                                                                                                                                                                                                                                                                                                                    |
| --------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `mint <name> <slot>`                    | Mint/import a new heirloom relic (60% of appraised value import fee to house)                                                                                                                                                                                                                                                                                                                             |
| `appraise <id>`                         | Show integer basis-point valuation with lineage, owner, deed, and demand multipliers                                                                                                                                                                                                                                                                                                                      |
| `list <id> <ask> [buyout]`              | List an owned relic on the auction house (2-day window, 2% listing fee)                                                                                                                                                                                                                                                                                                                                   |
| `bid <lot> <amt>`                       | Place a bid on an active lot with automatic escrow hold & prior-bidder refund                                                                                                                                                                                                                                                                                                                             |
| `buyout <lot>`                          | Purchase an active lot immediately at its buyout price                                                                                                                                                                                                                                                                                                                                                    |
| `cancel <lot>`                          | Cancel your active listing (only when zero bids exist)                                                                                                                                                                                                                                                                                                                                                    |
| `settle <lot>`                          | Settle an expired active lot (rejects double-settle & unexpired lots)                                                                                                                                                                                                                                                                                                                                     |
| `trade <merchant> <give_id> <want_id>`  | Open a two-phase swap trade with `merchant_a\|merchant_b\|merchant_c`                                                                                                                                                                                                                                                                                                                                     |
| `trade buy <merchant> <want_id> <gld>`  | Open a two-phase purchase offer for a merchant relic                                                                                                                                                                                                                                                                                                                                                      |
| `trade sell <merchant> <give_id> <gld>` | Open a two-phase sale offer for your relic                                                                                                                                                                                                                                                                                                                                                                |
| `trade lock`                            | Lock both sides (Phase 1: `Open -> Locked`)                                                                                                                                                                                                                                                                                                                                                               |
| `trade modify <gld>`                    | Modify player gold offer (resets locks/confirms & bumps revision)                                                                                                                                                                                                                                                                                                                                         |
| `trade cancel`                          | Cancel the active trade session                                                                                                                                                                                                                                                                                                                                                                           |
| `accept`                                | Execute two-phase lock -> confirm -> atomic `Trade.execute` & append provenance                                                                                                                                                                                                                                                                                                                           |
| `provenance <id>`                       | View full heirloom lineage chain, deeds, stats, and appraisal                                                                                                                                                                                                                                                                                                                                             |
| `deed <id> <tag>`                       | Inscribe a verified deed onto an owned relic (25g fee; increases provenance value). Season: reach 3000g net worth by day 30; expired lots auto-settle at dawn                                                                                                                                                                                                                                             |
| `market`                                | View all auction lots, status, escrow, and daily demand multipliers                                                                                                                                                                                                                                                                                                                                       |
| `inv`                                   | View player relics, `id-rpg-core` bag capacity/weight, and net worth                                                                                                                                                                                                                                                                                                                                      |
| `chat` / `say <msg>`                    | View or post in the `id-social` `Trade` channel (rate limited)                                                                                                                                                                                                                                                                                                                                            |
| `guild`                                 | View the Heirloom Bazaar Guild roster & merchant profiles                                                                                                                                                                                                                                                                                                                                                 |
| `graph`                                 | Toggle `id.heirloom-bazaar/v1:...` graph triples view                                                                                                                                                                                                                                                                                                                                                     |
| `audit`                                 | Verify ledger conservation, escrow exactness, inventory & provenance invariants                                                                                                                                                                                                                                                                                                                           |
| `nextday`                               | Advance market day, shift slot demand multipliers, and trigger NPC bids/listings                                                                                                                                                                                                                                                                                                                          |
| `hint`                                  | Suggest one concrete profitable/safe move from current state (pending-trade `accept`/`trade cancel`, expired-lot `settle`, affordable `deed`, under-appraisal `bid`, hot-demand/low-gold `list`, else `nextday`; after the season, `next`). Notice-only — no state mutation beyond the notice — and logged on the command tape like other non-mutating commands, so snapshot replay reproduces it exactly |
| `next`                                  | After a won/lost season, start a fresh bazaar at `seed + 1` (wrapping past `999999` to `0`) on a new command tape, like `seed`/`reset`. While the season is still active it only explains that and is logged for replay; it never wipes a live season                                                                                                                                                     |
| `seed <n>`                              | Re-initialize deterministically with seed `n` (`n % 1000000`)                                                                                                                                                                                                                                                                                                                                             |
| `help` / `legend` / `records` / `reset` | Show help, legend, toggle JSON export, or reset current seed                                                                                                                                                                                                                                                                                                                                              |

## Export & Save Schemas

### `records` JSON

Emits a single JSON object containing:

- `app_id`: `"heirloom-bazaar"`
- `seed`, `day`, `gold`, `escrow`, `house_fees`, `net_worth`, `lots_settled`, `trades_executed`, `provenance_links`, `relic_count`
- `conserved`: boolean from `Currency.conserved(m.auction.bank)`
- `audit_ok`: boolean verifying conservation, escrow-to-listing parity, and inventory invariants
- `score`: integer score matching `app_result.score`
- `graph_records`: `{ "subject", "predicate", "object" }` triples using `id.heirloom-bazaar/v1:player`, `id.heirloom-bazaar/v1:relic:<id>`, `id.heirloom-bazaar/v1:provenance:<id>:<hop>`, `id.heirloom-bazaar/v1:lot:<id>`, and `id.heirloom-bazaar/v1:guild:bazaar`
- `app_result`: standard score block (`result_kind: "score"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits `HB1:<seed>:<command_count>:<semicolon_separated_commands>`.
`restore` validates the `HB1` tag, canonical decimal `seed` (`< 1000000`), and `command_count`, replays every command from `init(seed)`, and confirms `snapshot(replayed) == raw`. Any malformed or tampered input falls back cleanly to `init(0)`. `hint` (and `next` while active) are ordinary logged commands on the tape; `next` after the season ends instead starts a fresh tape at `seed + 1`, exactly like `seed`/`reset`.

## Verification

From the repository root (remote CI is the supported verification path; `roc test` runs the 42 inline `expect` checks in `game/Game.roc`):

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/heirloom-bazaar/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/heirloom-bazaar/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/heirloom-bazaar/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/heirloom-bazaar/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app heirloom-bazaar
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
  (`Game.stdio_program`) targeting the native `x64musl`/`arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity (`app.toml` vs `game/Game.roc`)**: conforms to [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); `app.toml` declares `purity = "pure"` alongside `permissions = ["graph", "graph.read"]`, whereas `wants` (`game/Game.roc:1918-1919`, checked by the inline `expect` at `game/Game.roc:2677`) returns `wants = |_m| "{}"` unconditionally with zero runtime host subscriptions or capability requests (`Game.program` at `game/Game.roc:110`, `Game.stdio_program` at `game/Game.roc:117`, 42 inline `expect` checks).

## Manifest (`app.toml`) Audit

Line-by-line audit of `app.toml` against `game/Game.roc`, `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` at `84e8413a79490391728ac4649736b21891a39e64` (`2027-01-01T09:00:37Z`): **1 capability discrepancy flagged** (`purity = "pure"` with non-empty `permissions = ["graph", "graph.read"]` vs empty `wants`).

| Manifest Field                              | Declared Value                                                                                                        | Source Verification                                                                                             | Status      |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ----------- |
| `[app].id` / `name` / `version`             | `"heirloom-bazaar"` / `"Heirloom Bazaar"` / `"0.1.0"`                                                                 | `game/Game.roc:2213`, `L2225` emit `"app_id":"heirloom-bazaar"`                                                 | Match       |
| `[app].primary_genre` / `genres`            | `"economy"` / `["economy", "auction", "rpg", "social"]`                                                               | Matches cross-game heirloom auction economy in `game/Game.roc`                                                  | Match       |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                                                                          | `program/main.roc:10` binds `Game.program` (`game/Game.roc:100-110`)                                            | Match       |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/heirloom-bazaar"`                                                                                    | `web/main.roc:18` binds `Game.program`; route matches `app.id`                                                  | Match       |
| `[platforms].supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:18`, `stdio/main.roc:10` (`Game.stdio_program` at `game/Game.roc:112-117`) | Match       |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                                                                                     | Text-first auction house and line commands in `game/Game.roc` (2,759 lines, 42 `expect` tests)                  | Match       |
| `[platforms].wasm_bundle`                   | `"web/heirloom-bazaar-web.wasm"`                                                                                      | `web/build.sh:9` invokes `build-midway.sh` emitting `web/heirloom-bazaar-web.wasm`                              | Match       |
| `[platforms].purity` / `permissions`        | `"pure"` / `["graph", "graph.read"]`                                                                                  | `game/Game.roc:1918-1919` `wants` unconditionally returns `"{}"` (no runtime graph host requests)               | Discrepancy |
