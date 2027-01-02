# Texas Hold'em (holdem)

Texas Hold'em for 2 to 6 seats for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), part of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform. Chips are play chips only; nothing in the app stands for money.

## How a match goes

1. Seats `p1` to `p6`, as many as the match has, start with the same stack, 1000 by default. The button moves clockwise each hand among seats with chips. The next two seats post blinds of 10 and 20; heads-up, the button posts the small blind and acts first before the flop.
2. Each seat gets two hole cards, and the journal publishes the SHA-256 of the shuffled deck.
3. A betting round runs before the flop, after the flop (three board cards), after the turn (one card) and after the river (one card).
4. The hand ends when one seat is left, which takes the pot without showing, or at the showdown, where each remaining seat's best five of its seven cards is compared.
5. When the hand ends, the journal reveals the deck and checks it against its commitment. The match ends when one seat holds every chip.

## Rules enforced

- Play goes clockwise, and only the seat on turn may act.
- A seat facing a bet may fold, call, raise or go all in; with no bet it may check, bet or go all in.
- A bet is at least the big blind. A raise adds at least the size of the last full raise. An all-in for less is always allowed and has to be called, but it does not reopen the raising.
- All-ins split the pot into side pots. Each is won by the best hand among the seats that paid into it, and a split gives the odd chip to the first winner left of the button.

## Hand ranking

From highest: straight flush, four of a kind, full house, flush, straight, three of a kind, two pair, pair, high card. The ace plays high, or low in the five-high straight. Kickers break ties within a category.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p6` or `as spectator`.

- A seat sees its own hole cards, the hand they make with the board, and its options on its turn.
- Other seats appear only as stacks, bets and state. A spectator sees no hole card at all.
- Records carry stacks, bets, the board, the pot, the commitment and the journal, never a hole card. Hands are named only when shown at the showdown and in the reveal after the hand.
- A restore rebuilds the deck from the seed and hand number, so the hole cards and the commitment are always the dealer's own, and refuses a snapshot whose chips do not add up to the starting stacks.

## Commands

| Command                        | Effect                                                     |
| ------------------------------ | ---------------------------------------------------------- |
| `as p1..p6\|spectator`         | Choose the viewer                                          |
| `fold`, `check`, `call`        | Act on your turn                                           |
| `bet <amount>`                 | Open the betting                                           |
| `raise <total>`                | Raise your bet to a new total                              |
| `allin`                        | Put in your whole stack                                    |
| `new <seed> [players] [stack]` | Start a match of 2 to 6 seats with stacks of 100 to 100000 |
| `help`, `quit`                 | Show the commands, or end the session                      |

## Manifest & Platforms

Declared in [`app.toml`](app.toml) and implemented in [`core/App.roc`](core/App.roc):

- **Identity:** `id = "holdem"`, `name = "Texas Hold'em"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/holdem"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/holdem-web.wasm"`)
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc:159` declares `wants = |_model| "{}"`, conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md); 31 inline `expect` checks in `core/App.roc`)
- **Build & test:** From the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/holdem/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/holdem/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/holdem/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/holdem/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/holdem/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/holdem/core/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/holdem/program/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app holdem
nix develop ./pkgs/id --command bash pkgs/id/apps/holdem/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/holdem/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/holdem/stdio/build.sh
```

### Manifest (`app.toml`) Audit

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), platform entrypoints, and standalone build scripts:

| Field                                       | Declared value                                                                                                                                                           | Verified source                                                                                                                                        |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `[app].id` / `name` / `version`             | `holdem` / `Texas Hold'em` / `0.1.0`                                                                                                                                     | `app.toml:2-4`, `core/App.roc:924`, `core/App.roc:941` (`app_id: "holdem"`)                                                                            |
| `[app].description`                         | Texas Hold'em for 2 to 6 seats with play chips, per-viewer hole cards, side pots, and a SHA-256 commitment to every shuffled deck checked by a post-hand reveal journal. | `app.toml:5`                                                                                                                                           |
| `[app].primary_genre` / `genres`            | `card` / `["card", "tabletop"]`                                                                                                                                          | `app.toml:6-7`                                                                                                                                         |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                                                                                 | `app.toml:10-11`, [`program/main.roc`](program/main.roc) (`App.program`, `core/App.roc:73-83`), [`program/build.sh`](program/build.sh) (`holdem.wasm`) |
| `[interfaces.web].mode` / `route`           | `adapter` / `/holdem`                                                                                                                                                    | `app.toml:14-15`, [`web/main.roc`](web/main.roc) (`App.program`)                                                                                       |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`                                                                | `app.toml:18` (8 platforms)                                                                                                                            |
| `[platforms].default_surface` / `line_mode` | `semantic` / `true`                                                                                                                                                      | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`App.stdio_program`, `core/App.roc:85-94`), [`stdio/build.sh`](stdio/build.sh) (`holdem-stdio`)  |
| `[platforms].wasm_bundle`                   | `web/holdem-web.wasm`                                                                                                                                                    | `app.toml:21`, [`web/build.sh`](web/build.sh) (`--output=holdem-web.wasm`)                                                                             |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                                                                            | `app.toml:22-23`, `wants = \|_model\| "{}"` at `core/App.roc:158-159` (`31` inline `expect` checks)                                                    |

## `app_result` Schema

`records(model)` ([`core/App.roc`](core/App.roc) L922–L947, verified at `86e4be27a677`) emits a top-level JSON object (`app_id`, `viewer`, `hand`, `phase`, `turn`, `button`, `commitment`, `board`, `pot`, `stacks`, `bets`, `journal`, `steps`, `last_msg` [redacting private `HINT ` messages to `"HINT (private)"`], `app_result`) whose nested `app_result` object contains `app_id: "holdem"`, `result_kind: "match"`, `players` (active seat names), and `outcome` (winning seat name when `phase == "over"`, else `"in_progress"`). `snapshot` ([`core/App.roc`](core/App.roc) L958–L982) emits a 22-key JSON object (`v: "HOLDEM1"`, `seed`, `players`, `start_stack`, `hand_no`, `button`, `stacks`, `bets`, `contrib`, `in_hand`, `folded`, `allin`, `acted`, `phase`, `turn`, `current_bet`, `min_raise`, `winner`, `viewer`, `journal`, `steps`, `last_msg`), and `restore` ([`core/App.roc`](core/App.roc) L987–L1043) rebuilds the deck from `seed`/`hand_no` while enforcing chip conservation (`total(stacks) + total(contrib) == players * start_stack`).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:73-83`) targeting the Wasm32 8-callback Plaza ABI v1
  (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `core/App.roc:73-83`) targeting the Web Wasm ABI v1
  (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional
  diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:85-94`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform (with `stdio/build.sh` building `--target=x64musl`)
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: [`core/App.roc`](core/App.roc) lines 158–159
  implement `wants = |_model| "{}"` (no host subscriptions or requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`).

## Solo play (2026-12-24)

`cpu` plays the seat on turn (own hand + public info only), `hint` advises the seat on turn privately, `next`/`rematch` starts a new match after the end. A declared button row in the view drives the default-controls deck, text box, and Quake terminal.

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` apps are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).

### Manifest (`app.toml`) Audit

- **Run:** `20270102-055913z` (`2027-01-02T05:59:13Z` / `2027-01-01T23:59:13-06:00`)
- **Model:** `Gemini` (executing runtime exposes only the generic name `Gemini`)
- **Selection seed:** `Gemini|2027-01-02T05:59:13Z`
- **Base SHA:** `61955b4193261790a22f1ad4c5e2c2bf74ddd6a4`
- **Parity:** `id = "holdem"`, `name = "Texas Hold'em"`, `version = "0.1.0"`, `purity = "pure"`, `permissions = []`, `core/App.roc` (1442 lines, `31` col-0 `expect` checks at `L1162-1433`, `program` `L73-83`, `stdio_program` `L85-94`, `wants` `L158-159`, `layout` `L913`, `records` `L922-947` with `app_id: "holdem"` at `L924,941`), `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`, `program/build.sh:11`, `web/build.sh:11,18`, and `stdio/build.sh:9`; zero code drift.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
