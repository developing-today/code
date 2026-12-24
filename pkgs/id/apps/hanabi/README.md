# Hanabi (hanabi)

Cooperative Hanabi for 2 to 5 seats on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), part of the hidden-information game suite (#21455).

The app is pure: the deck is shuffled from the world seed, so the same commands give the same game on every platform.

## How a game goes

1. The deck has five colours (red, yellow, green, blue, white), each with three 1s, two 2s, two 3s, two 4s and one 5. Two or three seats hold five cards each; four or five seats hold four. `seats <n>` picks 2 to 5 seats before the first move.
2. On your turn you do one thing:
   - `hint <seat> <colour|number>` spends a clue token and marks every card in that seat's hand that matches. It must touch at least one card, and you cannot hint yourself.
   - `play <slot>` plays a card. If it continues its colour's firework it scores, and finishing a firework with a 5 returns a clue token. Otherwise it burns a fuse.
   - `discard <slot>` discards a card and returns a clue token. It is refused while all eight tokens are in hand.
3. A played or discarded card is replaced from the deck. Once the deck runs out, every seat, the one who drew the last card included, takes one more turn.
4. The game ends when the last round is over, all five fireworks reach 5, or the third fuse burns. The score is the sum of the fireworks, 25 at most.

## Hidden information

Hanabi inverts the usual projection. Every view is for one viewer, picked with `as p1` to `as p5` or `as spectator`.

- A seat sees every other hand in full, with the hints each card has received in brackets.
- Its own hand shows only what hints told it: `R?` for a card known to be red, `?3` for a known 3, `??` for nothing.
- A spectator sees every hand.
- Records carry the fireworks, discards, tokens, deck size and journal, never a hand, so a seat reading the records learns nothing about its own cards.

## Commands

| Command                                              | Effect                                          |
| ---------------------------------------------------- | ----------------------------------------------- |
| `as p1..p5\|spectator`                               | Choose the viewer                               |
| `seats <2-5>`                                        | Set the number of seats before play starts      |
| `hint <seat> <red\|yellow\|green\|blue\|white\|1-5>` | Give a hint (a colour's first letter works too) |
| `play <slot>`                                        | Play the card in a slot, counted from 1         |
| `discard <slot>`                                     | Discard the card in a slot                      |
| `reset`                                              | Start a new game with the same seats            |
| `help`, `quit`                                       | Show the commands, or end the session           |

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/hanabi/core/main.roc
bash apps/hanabi/program/build.sh
bash apps/hanabi/web/build.sh
bash apps/hanabi/stdio/build.sh
```
