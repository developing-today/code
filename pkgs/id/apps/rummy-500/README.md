# Rummy 500 (rummy-500)

Two-seat Rummy 500 across all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), played to 500. Cards go on the table in sets and runs, any card can be laid off onto any meld, and the cards left in a hand count against it, so a round can score below zero. Part of the card games in the hidden-information game suite (#21455).

Solo by default: you are `p1` and `p2` is a deterministic CPU that plays its whole turn as soon as the turn passes to it, judging only its own hand and the public pile, melds and scores — never your hand or the order of the stock. `hotseat` hands both seats to humans sharing the screen, and `cpu p1` swaps the CPU to the other seat so you play `p2`.

The app is pure (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, web route `/rummy-500`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/rummy-500-web.wasm"`, 28 inline `expect` tests in `core/App.roc`): it reads no clock and no random source. Each round's deck is shuffled from the match seed and the round number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed>`.

## How a round goes

1. Seats `p1` and `p2` each get thirteen cards. One card starts the discard pile and the other twenty-five are the stock. `p1` deals the first round, the deal alternates, and the non-dealer plays first — in a solo game the CPU leads round one and its first turn is already played when you arrive.
2. A turn starts with a draw: `draw` takes the top of the stock, and `take <card>` takes that card from the discard pile together with every card above it.
3. A card dug out from under other cards must go on the table that same turn, so the pile may only be dug into when that card can be melded with cards in hand (the other taken cards count) or laid off onto a meld already down. The top card taken alone has no such duty, but it may not be thrown straight back unless it is your last card. Melding or laying off the dug card's partners first is refused if that would strand it.
4. The seat may then meld with `meld <card> <card> <card>...` and lay single cards off with `lay <card> [meld number]`, onto its own melds or the other seat's.
5. The turn ends with `discard <card>`. A seat that has put every card on the table, or discards its last card, goes out.
6. The round ends when a seat goes out, or after the discard of the turn that drew the last stock card.

The view always shows the goal and who leads (and what the trailer still needs), your deadwood and round net, and warnings when a seat is near 500 or the stock is about to end the round, plus a `[Draw] [Take] [Meld] [Lay] [Discard] [Hint] [Score] [Next]` button row. When the match ends, a game-over banner names the winner and `next` deals a rematch on the following seed with the same solo or hotseat setup; `reset` replays the same seed with the same setup.

## Melds and scoring

- A set is three or four cards of one rank. A run is three or more cards of one suit in sequence. The ace is high after the king or low before the two, never both, so K-A-2 is no run.
- Each seat scores every card it put on the table, its lay-offs included, and loses every card still in its hand.
- Two to nine count face value, ten and court cards 10, aces 15. An ace in a run below the two counts 1 on the table.
- After a round, a seat at 500 or more with the higher total wins. When the totals are level, another round is dealt.

## Hidden information

Every view is a projection for one viewer, picked with `as p1`, `as p2` or `as spectator`. In a solo game the CPU seat can never be picked as the viewer, so its hand stays hidden.

- A seat sees its own hand. The other hand appears only as a card count. A spectator sees no hand at all.
- The discard pile and the melds are public, with the seat that laid each card.
- Records carry the pile, the table, counts, scores, the leader, the CPU seat and the journal, never a card still in a hand. A drawn card is never named outside its own hand. The journal lists the hands only once a round is scored.
- A snapshot is the seed, the CPU seat and the accepted moves (the CPU's moves are recorded like any others, so replay never re-runs it). A restore replays them, so every hand is always the one the seed dealt, and a move list that does not replay is refused. A legacy snapshot without a CPU seat restores as the hotseat game it was.

## Commands

| Command                        | Effect                                                           |
| ------------------------------ | ---------------------------------------------------------------- |
| `draw` (`stock`)               | Take the top card of the stock                                   |
| `take <card>` (`pile`, `dig`, `grab`) | Take that card and all above it from the pile             |
| `meld <card> <card> <card>...` | Put a set or a run on the table                                  |
| `lay <card> [meld number]` (`layoff`) | Lay a card off onto a meld (the first it fits, or the one named) |
| `discard <card>` (`throw`, `drop`) | End the turn                                                 |
| `hint` (`tip`, `suggest`)      | Advice for your seat: take or draw, a meld or lay-off, or the discard that sheds the most deadwood |
| `score` (`scores`, `leader`)   | Scores, leader, what each seat needs, your deadwood and round net |
| `next` (`rematch`, `again`, `go`) | After game over, deal a rematch with the same setup; mid-match, nudge a waiting CPU |
| `solo`                         | You are `p1`, the CPU is `p2` (the default)                      |
| `cpu p1\|p2\|off`              | Put the CPU on a seat, or turn it off                            |
| `hotseat` (`versus`, `2p`)     | Both seats human                                                 |
| `as p1\|p2\|spectator`         | Choose the viewer (never the CPU seat)                           |
| `new <seed>`                   | Start a new match, keeping the solo or hotseat setup             |
| `reset` (`restart`)            | Replay the same seed, keeping the setup                          |
| `help`, `usage`, `quit`        | Show the commands, or end the session                            |

Aliases are canonicalised before dispatch, so recorded moves, snapshots and replays only ever hold `draw`, `take`, `meld`, `lay` and `discard`. A bare `take`, `meld`, `lay` or `discard` asks for a hint instead of failing, so the button row and the host's default controls can drive the game.

Cards are written rank then suit, in either case: `AC`, `10D` or `TD`, `QS`, `5H`.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/rummy-500/core/main.roc
bash apps/rummy-500/program/build.sh
bash apps/rummy-500/web/build.sh
bash apps/rummy-500/stdio/build.sh
```
