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
2026-12-03; connect-four, reversi, mancala, go, yacht, farkle, craps, paddle-ball, bricks, light-trails, backgammon and trio-drop were added with their apps on 2026-12-09.

| App            | Witness property                                                                                                              |
| -------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| qr             | Generation as a pure function of input                                                                                        |
| chess          | Turn-taking over shared state                                                                                                 |
| checkers       | Turn-taking over shared state                                                                                                 |
| tic-tac-toe    | Turn-taking over shared state (smallest complete proof)                                                                       |
| connect-four   | Turn-taking over shared state with a gravity rule every peer applies                                                          |
| reversi        | Turn-taking over shared state where a move flips lines and a blocked player is passed over                                    |
| mancala        | Turn-taking over shared state where one move sows the whole board and can keep the turn                                       |
| go             | Turn-taking over shared state where captures flood-fill groups and legality depends on the previous board                     |
| yacht          | Seeded randomness every peer reproduces: dice rolled from generator state kept in the snapshot                                |
| farkle         | Seeded randomness with a choice: set scoring dice aside, then press your luck or bank the turn                                |
| craps          | Seeded randomness across a multi-roll round: a point carried from roll to roll until it settles                               |
| backgammon     | Seeded randomness under a full rule set: hits, the bar and bearing off, with the turn passed when no move is left             |
| paddle-ball    | Real-time play on the host tick clock: two paddles and a ball, bounces drawn from the seeded generator                        |
| bricks         | Pointer precision on the host tick clock: the paddle follows the pointer column for column                                    |
| light-trails   | Two- to four-player real-time lockstep: every rider moves on the same tick on every peer                                      |
| trio-drop      | Held-key timing on the host tick clock: a delayed auto shift, then a column a tick until the key is let go                    |
| asteroids      | Real-time input at rendering rate                                                                                             |
| space-invaders | Real-time input at rendering rate                                                                                             |
| pacifism       | Real-time input at rendering rate                                                                                             |
| decks          | Markdown slide parsing and bounded navigation; not a playing-card engine                                                      |
| cells          | Simulation at cellular scale                                                                                                  |
| colony         | Simulation at cellular scale                                                                                                  |
| orbit          | Simulation at orbital scale                                                                                                   |
| chip8          | Hosting a foreign platform: an emulator with a fixed capability footprint (framebuffer, keypad, timer, beeper — nothing else) |

## To build

Grouped by the property each app will prove, in the chapter's building
order. The hidden-information group is the catalogue's most important
gap: it is the one classic property with no witness in the current
tree, and it is a security property, not a gameplay one.

| App                                          | Property it will prove                                                                            |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| four-function calculator                     | Pure computation at level 0; the first memo-cache citizen (IDEA-0474)                             |
| solitaire                                    | Single-player completeness: a full game with no second writer                                     |
| dice family (pig, yahtzee-style, backgammon) | Randomness audit: seed and journal make every roll auditable after the fact                       |
| poker (one variant)                          | Hidden information: a client cannot read what its capability does not grant                       |
| blackjack                                    | Hidden information (dealer state)                                                                 |
| mastermind                                   | Hidden information (the codemaker's secret)                                                       |
| battleship                                   | Hidden information (fleet placement)                                                              |
| unit/currency converter                      | Fetch-impure computation with declared sources and capture lifetimes (IDEA-0473)                  |
| programmer's calculator                      | Exact integer/bit semantics: the Wasm determinism witness (IDEA-0472)                             |
| go (9×9 first)                               | Turn-taking over shared state at board scale                                                      |
| reversi                                      | Turn-taking over shared state                                                                     |
| snake                                        | Real-time input at rendering rate                                                                 |
| breakout                                     | Real-time input at rendering rate                                                                 |
| pong                                         | Real-time input at rendering rate                                                                 |
| playing-card substrate                       | Deck representation and operations for card-game starters; the slide viewer is not this substrate |
| war                                          | The smallest two-player card proof                                                                |
| personal calendar                            | Journal-pure state; recurrence rules as pure functions                                            |
| shared world calendar                        | Multi-writer scheduling: concurrent edits to one object set                                       |
| countdown/anniversary calendar               | Time as a declared input class — the level system must show it                                    |
| a turn game with spectator mode              | Spectators and replay: journal replay as the replay mechanism                                     |
