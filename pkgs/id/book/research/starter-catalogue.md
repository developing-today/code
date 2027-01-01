# Starter-library catalogue: the living conformance record

This catalogue is the living conformance record for the starter library
(IDEA-0484, filed as #18844). It pairs each starter app with the one
platform property it proves, so a platform regression always has a named
witness app. The proposal and rationale live in
[Apps: kinds not yet built, a starter library, and fantasy consoles](research-apps.md);
this page is the record that stays current.

**The flip rule.** When a starter app lands, its catalogue row flips
from ○ (to build) to ● (in tree) in the same PR that lands the app —
never in a later cleanup PR. A row may not flip on a partial landing:
the app must exist under `pkgs/id/apps/` in the form the row names.
Likewise, removing or renaming an app updates its row in the same PR.
A platform change that breaks a property below is expected to name the
witness row it affects in its PR description.

## In tree

Every row in this table was verified against `pkgs/id/apps/` on
2026-12-03; connect-four, reversi, mancala, go, yacht, farkle, craps, paddle-ball, bricks, light-trails, backgammon and trio-drop were added with their apps on 2026-12-09. On 2026-12-22, the table was reconciled against `pkgs/id/apps/*/app.toml` to flip calc-basic, calc-prog, calc-units-fx, patience, pig-picnic, holdem, velvet-twenty-one, mastermind, battleship, cal-personal, and cal-shared into tree and remove duplicate rows already represented here. On 2026-12-31 (`3a1167a3`, 387 `pkgs/id/apps/*/app.toml` manifests), `snake-arena` was flipped into tree after [`pkgs/id/apps/snake-arena/app.toml`](../../apps/snake-arena/app.toml) landed.

| App               | Witness property                                                                                                                                                                                   |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| qr                | Generation as a pure function of input                                                                                                                                                             |
| calc-basic        | Pure computation at level 0: exact base-10 arithmetic (`+ - * /`, precedence, parentheses, percent, memory) on Roc `Dec`                                                                           |
| calc-prog         | Exact integer/bit semantics: fixed-width (8/16/32/64-bit) register with wrapping arithmetic, bitwise ops, shifts, and base views                                                                   |
| calc-units-fx     | Dimension-checked unit arithmetic and currency conversion from a pinned ECB reference table with a visible provenance banner                                                                       |
| chess             | Turn-taking over shared state                                                                                                                                                                      |
| checkers          | Turn-taking over shared state                                                                                                                                                                      |
| tic-tac-toe       | Turn-taking over shared state (smallest complete proof)                                                                                                                                            |
| connect-four      | Turn-taking over shared state with a gravity rule every peer applies                                                                                                                               |
| reversi           | Turn-taking over shared state where a move flips lines and a blocked player is passed over                                                                                                         |
| mancala           | Turn-taking over shared state where one move sows the whole board and can keep the turn                                                                                                            |
| go                | Turn-taking over shared state where captures flood-fill groups and legality depends on the previous board                                                                                          |
| patience          | Single-player completeness: a full Klondike-style solitaire game with a seeded deal and face-down cards kept out of every view                                                                     |
| yacht             | Seeded randomness every peer reproduces: dice rolled from generator state kept in the snapshot                                                                                                     |
| farkle            | Seeded randomness with a choice: set scoring dice aside, then press your luck or bank the turn                                                                                                     |
| craps             | Seeded randomness across a multi-roll round: a point carried from roll to roll until it settles                                                                                                    |
| backgammon        | Seeded randomness under a full rule set: hits, the bar and bearing off, with the turn passed when no move is left                                                                                  |
| pig-picnic        | Seeded randomness in a pig-style race to 30 points before a hungry pig raids the blanket                                                                                                           |
| holdem            | Hidden information: 2-to-6-seat Texas Hold'em with per-viewer hole cards and SHA-256 deck commitments checked on reveal                                                                            |
| velvet-twenty-one | Hidden information: five hands of blackjack with soft aces, naturals, and a double-down option                                                                                                     |
| mastermind        | Hidden information: secret four-peg code of six colours hidden from the guesser until the game ends                                                                                                |
| battleship        | Hidden information: two-player fleet placement where each viewer sees only its own fleet and SHA-256 commitments verify reveal                                                                     |
| paddle-ball       | Real-time play on the host tick clock: two paddles and a ball, bounces drawn from the seeded generator                                                                                             |
| bricks            | Pointer precision on the host tick clock: the paddle follows the pointer column for column                                                                                                         |
| light-trails      | Two- to four-player real-time lockstep: every rider moves on the same tick on every peer                                                                                                           |
| trio-drop         | Held-key timing on the host tick clock: a delayed auto shift, then a column a tick until the key is let go                                                                                         |
| asteroids         | Real-time input at rendering rate                                                                                                                                                                  |
| space-invaders    | Real-time input at rendering rate                                                                                                                                                                  |
| pacifism          | Real-time input at rendering rate                                                                                                                                                                  |
| snake-arena       | Real-time input at rendering rate: simultaneous-move 8x8 AI duel snake arena with deterministic replay ([`app.toml`](../../apps/snake-arena/app.toml))                                             |
| decks             | Markdown slide parsing and bounded navigation; not a playing-card engine                                                                                                                           |
| cells             | Simulation at cellular scale                                                                                                                                                                       |
| colony            | Simulation at cellular scale                                                                                                                                                                       |
| orbit             | Simulation at orbital scale                                                                                                                                                                        |
| cal-personal      | Journal-pure personal calendar with RFC 5545 iCalendar import/export and daily-to-yearly recurrence rules with exceptions                                                                          |
| cal-shared        | Multi-writer shared calendar on a mergeable operation log with visible concurrent-edit conflicts and per-viewer `VFREEBUSY`                                                                        |
| chip8             | Hosting a cartridge machine as an app: a Roc CHIP-8 bytecode emulator with a fixed capability footprint (framebuffer, keypad, timer, beeper — nothing else); not an ID/Roc app platform (`#32083`) |

## To build

Grouped by the property each app will prove, in the chapter's building
order. Hidden-information witnesses (`holdem`, `velvet-twenty-one`,
`mastermind`, `battleship`) and the calendar pair (`cal-personal`,
`cal-shared`) have landed in tree; the remaining gaps below still need
named starter manifests under `pkgs/id/apps/`.

| App                             | Property it will prove                                                                            |
| ------------------------------- | ------------------------------------------------------------------------------------------------- |
| playing-card substrate          | Deck representation and operations for card-game starters; the slide viewer is not this substrate |
| war                             | The smallest two-player card proof                                                                |
| countdown/anniversary calendar  | Time as a declared input class — the level system must show it                                    |
| a turn game with spectator mode | Spectators and replay: journal replay as the replay mechanism                                     |

## Canonical living specifications and CI

- **Capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (97-entry `PRODUCTION_CATALOG_ENTRIES` — 84 runtime providers + 13 `PlatformModule`s — and 2 `CLIENT_CATALOG_ENTRIES`, 7 `CapErrorCode` wire codes, and typed `CapError::*` constructors).
- **Host ABIs & platforms:** Plaza Host ABI v1 in [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired `plaza_compiler_dialect_version() -> 1` and `plaza_state_codec_version() -> 1`), Web Wasm ABI v1 in [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and native 3-callback stdio in [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc).
- **Shell contract:** [`shell-contract.v1.json`](../../contract/shell-contract.v1.json) (version 1, revision 30; 4 transports: `iroh`, `websocket`, `ssh-exec`, `https`).
- **Schedules & CI workflows:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md), [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` / `08:41 UTC` plus `workflow_dispatch`, `5`–`60` minute per-job timeouts), [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` / `07:17 UTC` plus `workflow_dispatch`), and [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
