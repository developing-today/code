# Bridge (bridge)

Bridge uses a deterministic 52-card deal for four seats. The seed and hand number determine the same shuffled deck on every platform. Before dummy is exposed, a seat sees its own hand and only counts for the others; public records contain no unplayed card faces. Played cards and the public deck commitment are recorded.

Commands: `as n|e|s|w|spectator`, `bid <1C..7NT|pass|double|X|redouble|XX>`, `play <card>`, `hint`, `cpu`, `next`, `new <seed>`, `help`, and `quit`. The text layout and stdio view include a button row (`[bid pass] [hint] [cpu] [next] [help]`) whose labels are those command words. Both Wasm hosts use the same portable view with legal bids, seat changes and playable cards for the current viewer.

The acceptance test uses a permutation oracle: all 52 cards occur exactly once, each hand contains 13, and neighboring seat projections do not reveal one another's hand. The auction rotates from the dealer (north on the first hand), rejects out-of-turn and non-increasing bids, enforces opposing-partnership doubles and same-partnership redoubles, and closes after three passes following a contract or four opening passes. Auction calls are public in the view/record and survive snapshot restore.

After a contract closes, the opening leader is left of declarer (the first bidder in the final strain from declarer's partnership). Legal card plays enforce turn order and follow-suit when possible; declarer plays dummy's cards after the opening lead. Dummy's hand stays hidden until that lead, then is visible to every viewer. Trick winners follow trump/no-trump rules and lead the next trick; records publish played cards and per-seat trick counts, and snapshots replay legal plays. After all 52 cards have been played, the public view and record reveal the shuffled deck and report whether it matches the deal-time SHA-256 commitment.

Duplicate scoring is implemented with cumulative NS/EW totals that only grow. Vulnerability rotates by hand number (hand 1 none, 2 NS, 3 EW, 4 both, then repeats). A made contract scores its trick score (minor 20, major 30, no-trump 40 then 30 per level trick; doubled ×2, redoubled ×4), a game bonus (300, or 500 vulnerable) when the trick score reaches 100 and 50 otherwise, slam bonuses (small 500/750, grand 1000/1500), the doubled/redoubled insult (50/100), and overtricks at the undoubled, doubled, or redoubled rate for the vulnerability. A defeated contract pays the defenders the duplicate undertrick penalties (undoubled 50/100 per trick; doubled 100 then 200s non-vulnerable, 200 then 300s vulnerable; redoubled double the doubled penalty). The completion message reports the contract, declarer, made/down margin, the points each side gained, and the running totals; the view also shows the contract goal (tricks needed, tricks taken by each side, how many declarer's side still needs and how many the defenders need to set), the cumulative score, and the vulnerability. Records carry `score_ns`, `score_ew`, `cpu`, `vulnerability`, and `tricks_needed`.

`next` deals the following hand after a completed or passed-out hand, keeping the seed, viewer, CPU mode, and cumulative scores; it is an error while a hand is still in progress. `cpu` toggles solo mode: the human is south, CPU seats always pass in the auction (so a solo contract is declared by south with north as dummy), and in play a CPU seat follows suit if able, ducks under partner's winning card, otherwise plays its cheapest winning card or its lowest legal card, leading its lowest non-trump card. CPU seats act inside `update` until it is south's turn or the hand ends. `hint` reads only the viewer's own hand: in the auction it reports high-card points and the longest suit with a rough opening suggestion (pass under 12, 1NT for a balanced 15–17, otherwise one of the longest suit), and in play it suggests a card for the hand the viewer controls using the CPU choice logic. Snapshots (`BRIDGE2`) carry the hand number, CPU mode, and cumulative scores alongside the seed and call logs; restore replays the calls with CPU off so recorded CPU actions do not act twice, then applies the saved CPU mode and scores. Legacy saves without those fields restore as hand 1 with CPU off and the replayed scores.

## Manifest & Platforms

Declared in [`app.toml`](app.toml) and implemented in [`core/App.roc`](core/App.roc):

- **Identity & metadata:** `id = "bridge"`, `name = "Bridge"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`
- **Program entrypoint:** `[program]` `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/bridge"`, `wasm_bundle = "web/bridge-web.wasm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & I/O:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:809-810` sets `wants = |_m| "{}"`)

Run unit tests and host builds from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/bridge/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bridge/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bridge/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bridge/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/bridge/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/bridge/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/bridge/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/examples/roc-world/test/web-world-parity.mjs bridge
nix develop ./pkgs/id --command node pkgs/id/examples/roc-world/test/world-contract.mjs bridge
nix develop ./pkgs/id --command python3 pkgs/id/examples/roc-stdio/test/stdio-contract.py bridge
python3 -I pkgs/id/scripts/roc_app_census.py --check --app bridge
```

- `core/App.roc` contains 28 inline `expect` tests executed via `core/main.roc`.
- `program/build.sh` builds, optimizes (`wasm-opt -Os --all-features`), strips, and validates `program/bridge.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `web/build.sh` builds, optimizes, strips, validates, and checks `wasm_size_budget` on `web/bridge-web.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `stdio/build.sh` builds `stdio/bridge-stdio` (`--target=x64musl`).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program`, [`core/App.roc`](core/App.roc) lines 46–57) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`, bundle `web/bridge-web.wasm`) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports `web_error_ptr` / `web_error_len`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program`, [`core/App.roc`](core/App.roc) lines 58–63) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **`roc-world` ABI & WANTS:** [`core/App.roc`](core/App.roc) (lines 809–810) implements `wants = |_m| "{}"`, matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (lines 22–23) and conforming to the [`roc-world` capability protocol](../../examples/roc-world/ABI.md#capability-protocol) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Public `records` JSON (`core/App.roc`):** Always emits 23 fields: `game` (`"bridge"`), `hand`, `hand_counts`, `deck_commitment`, `auction_calls`, `contract`, `doubled`, `auction_closed`, `declarer`, `play_turn`, `hand_complete`, `trick_cards`, `trick_players`, `played_cards`, `played_players`, `tricks_taken`, `dummy_visible`, `score_ns`, `score_ew`, `cpu`, `vulnerability`, `tricks_needed`, and `app_result`. Once `hand_complete` is true, appends `revealed_deck` and `reveal_commitment_valid`.
- **Snapshot & restore (`core/App.roc`):** `snapshot` emits JSON with `v` (`"BRIDGE2"`), `seed`, `hand_no`, `viewer`, `cpu`, `score_ns`, `score_ew`, `auction_calls`, `play_calls`, and optional `notice` (for allowlisted viewer/help/quit/CPU/hint/error notices). `restore` accepts `"BRIDGE2"`, `"BRIDGE1"`, or a legacy numeric seed (up to 12 digits), validates `seed < 1000000007` and `1 <= hand_no <= 10000`, and falls back to `init(0)` on invalid input or replay failure.

## Scheduled CI coverage

Nightly CI runs `roc test` on [`program/main.roc`](program/main.roc) inside the
[`id roc game`](../../../../.github/workflows/id-roc-game.yml) workflow's
`board-games` job (scheduled daily at `17 7 * * *` UTC plus `workflow_dispatch`,
`timeout-minutes: 60`; tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)).
Local Wasm builds use [`program/build.sh`](program/build.sh). Repository-wide `pkgs/id` checks run in [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml), and flat `r3` producer patch handoffs follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), platform entrypoints, and build scripts:

| Manifest Field                              | Declared Value                          | Source / Build Verification                                                                                    | Status  |
| :------------------------------------------ | :-------------------------------------- | :------------------------------------------------------------------------------------------------------------- | :------ |
| `[app].id` / `name` / `version`             | `"bridge"` / `"Bridge"` / `"0.1.0"`     | Matches `app_id` `"bridge"` in `records` (`core/App.roc:783`) and README title                                 | Aligned |
| `[app].primary_genre` / `genres`            | `"card"` / `["card", "tabletop"]`       | Matches four-seat deterministic Bridge implementation in `core/App.roc`                                        | Aligned |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`            | `program/main.roc:2,10` binds `roc-world` platform to `App.program` (`core/App.roc:57`)                        | Aligned |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/bridge"` | Matches web adapter mount and `web/main.roc:2,10` (`App.program`)                                              | Aligned |
| `[platforms].supported`                     | 8 platforms (`roc-world` .. `roc-ssh`)  | `program/`, `web/`, and `stdio/` (`stdio/main.roc:10` -> `App.stdio_program` at `core/App.roc:63`) all present | Aligned |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                       | Text layout and stdio commands, portable Wasm view                                                             | Aligned |
| `[platforms].wasm_bundle`                   | `"web/bridge-web.wasm"`                 | Matches `--output=bridge-web.wasm` in `web/build.sh:11`                                                        | Aligned |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                         | Matches `wants = \|_m\| "{}"` (`core/App.roc:809-810`); 28 inline `expect` checks                              | Aligned |
