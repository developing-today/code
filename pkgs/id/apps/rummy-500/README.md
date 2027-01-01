# Rummy 500 (rummy-500)

Two-seat Rummy 500 across all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), played to 500. Cards go on the table in sets and runs, any card can be laid off onto any meld, and the cards left in a hand count against it, so a round can score below zero. Part of the card games in the hidden-information game suite (#21455).

The app is pure (`id = "rummy-500"`, `name = "Rummy 500"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/rummy-500`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/rummy-500-web.wasm"`, 26 inline `expect` tests in `core/App.roc`): it reads no clock and no random source. Each round's deck is shuffled from the match seed and the round number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed>`.

## How a round goes

1. Seats `p1` and `p2` each get thirteen cards. One card starts the discard pile and the other twenty-five are the stock. `p1` deals the first round, the deal alternates, and the non-dealer plays first.
2. A turn starts with a draw: `draw` takes the top of the stock, and `take <card>` takes that card from the discard pile together with every card above it.
3. A card dug out from under other cards must go on the table that same turn, so the pile may only be dug into when that card can be melded with cards in hand (the other taken cards count) or laid off onto a meld already down. The top card taken alone has no such duty, but it may not be thrown straight back.
4. The seat may then meld with `meld <card> <card> <card>...` and lay single cards off with `lay <card> [meld number]`, onto its own melds or the other seat's.
5. The turn ends with `discard <card>`. A seat that has put every card on the table, or discards its last card, goes out.
6. The round ends when a seat goes out, or after the discard of the turn that drew the last stock card.

## Melds and scoring

- A set is three or four cards of one rank. A run is three or more cards of one suit in sequence. The ace is high after the king or low before the two, never both, so K-A-2 is no run.
- Each seat scores every card it put on the table, its lay-offs included, and loses every card still in its hand.
- Two to nine count face value, ten and court cards 10, aces 15. An ace in a run below the two counts 1 on the table.
- After a round, a seat at 500 or more with the higher total wins. When the totals are level, another round is dealt.

## Hidden information

Every view is a projection for one viewer, picked with `as p1`, `as p2` or `as spectator`.

- A seat sees its own hand. The other hand appears only as a card count. A spectator sees no hand at all.
- The discard pile and the melds are public, with the seat that laid each card.
- Records carry the pile, the table, counts, scores and the journal, never a card still in a hand. A drawn card is never named outside its own hand. The journal lists the hands only once a round is scored.
- A snapshot is the seed and the accepted moves. A restore replays them, so every hand is always the one the seed dealt, and a move list that does not replay is refused.

## Commands

| Command                        | Effect                                                           |
| ------------------------------ | ---------------------------------------------------------------- |
| `as p1\|p2\|spectator`         | Choose the viewer                                                |
| `draw`                         | Take the top card of the stock                                   |
| `take <card>`                  | Take that card and all above it from the pile                    |
| `meld <card> <card> <card>...` | Put a set or a run on the table                                  |
| `lay <card> [meld number]`     | Lay a card off onto a meld (the first it fits, or the one named) |
| `discard <card>`               | End the turn                                                     |
| `new <seed>`                   | Start a new match                                                |
| `help`, `quit`                 | Show the commands, or end the session                            |

Cards are written rank then suit, in either case: `AC`, `10D` or `TD`, `QS`, `5H`.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/rummy-500/core/main.roc
bash apps/rummy-500/program/build.sh
bash apps/rummy-500/web/build.sh
bash apps/rummy-500/stdio/build.sh
```

## Solo play (2026-12-24)

`cpu` plays the seat on turn (own hand + public info only), `hint` advises the seat on turn privately, `next`/`rematch` starts a new match after the end. A declared button row in the view drives the default-controls deck, text box, and Quake terminal.

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (native `roc-world` host ABI) and [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI).
- **Platform bindings**:
  - `program/main.roc` — binds `App.program` to the `roc-world` platform.
  - `web/main.roc` — binds `App.program` to the `roc-web-wasm` platform (`wasm_bundle = "web/rummy-500-web.wasm"`).
  - `stdio/main.roc` — binds `App.stdio_program` to the `roc-stdio` platform.
- **Manifest & capability parity (`app.toml` vs `core/App.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []`.
  - `wants` (`core/App.roc:141-142`) returns `"{}"` unconditionally (`wants = |_model| "{}"`), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.

### Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/rummy-500/app.toml`, `core/App.roc` (1,370 lines, 26 inline `expect` checks at `L1114-1350`), and platform build scripts (`base_sha` `08636e07f4e2734429942eaf64f550aeecf36b23`, 0 code-level drift):

| Manifest field (`app.toml`)                 | Declared value                                                                                            | Verified source / artifact                                                                    |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| `[app] id`                                  | `"rummy-500"`                                                                                             | `core/App.roc:899,916` (`app_id = "rummy-500"` in `records`)                                  |
| `[app] name` / `version`                    | `"Rummy 500"` / `"0.1.0"`                                                                                 | `README.md` title & manifest metadata                                                         |
| `[app] primary_genre` / `genres`            | `"card"` / `["card", "tabletop"]`                                                                         | Two-seat Rummy 500 card game                                                                  |
| `[program] kind` / `source`                 | `"roc-world"` / `"program/"`                                                                              | `program/main.roc` (`App.program`, `core/App.roc:81`) & `program/build.sh` (`rummy-500.wasm`) |
| `[interfaces.web] mode` / `route`           | `"adapter"` / `"/rummy-500"`                                                                              | `web/main.roc` (`App.program`) & `web/build.sh`                                               |
| `[platforms] supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `program/main.roc`, `web/main.roc`, `stdio/main.roc` (`App.stdio_program`)                    |
| `[platforms] default_surface` / `line_mode` | `"semantic"` / `true`                                                                                     | `core/App.roc:864-865` (`layout`) & `stdio/build.sh` (`rummy-500-stdio`)                      |
| `[platforms] wasm_bundle`                   | `"web/rummy-500-web.wasm"`                                                                                | `web/build.sh` emits `rummy-500-web.wasm`                                                     |
| `[platforms] purity` / `permissions`        | `"pure"` / `[]`                                                                                           | `core/App.roc:141-142` (`wants = \|_model\| "{}"`)                                            |
