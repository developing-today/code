# Gilded Draw

Try to finish five hands above five play chips. X deals five cards for one chip. A and D move the cursor. Z toggles a hold on the selected card. X replaces all unheld cards once, left to right, and settles the hand. You may keep all five or discard all five. A fresh 52-card deck supplies each hand.

T means ten. C, D, H and S mean clubs, diamonds, hearts and spades. An ace may be high or low in a straight. A pair of tens or lower returns nothing. The highest qualifying hand pays once.

| Hand            | Chips returned, including the stake |
| --------------- | ----------------------------------- |
| Jacks or better | 1                                   |
| Two pair        | 2                                   |
| Three of a kind | 3                                   |
| Straight        | 4                                   |
| Flush           | 6                                   |
| Full house      | 9                                   |
| Four of a kind  | 25                                  |
| Straight flush  | 50                                  |
| Royal flush     | 250                                 |

Seed zero route `xdzaazxxxxxxxxzdzdzx` keeps two aces on the first deal, redraws everything on the next three and keeps three tens on the last. It ends with seven chips.

All chips are fictional, local to the run and have no monetary value. There are no purchases or external services. The seeded sequence is reproducible. Use `reset` to replay it.

## Platforms and build

`app.toml` declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) at route `/gilded-draw` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/gilded-draw-web.wasm"` (`game/Game.roc` returns `wants = |_m| "{}"` and includes 25 inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Word/button controls (`[Left] [Right] [Hold] [Hint] [Deal] [Draw] [Next] [Reset]`, also `play`/`enter`/`restart`) mirror A/D/Z/H/X/N in any casing, from buttons, a text box, or a terminal alike. `hint` keeps a made hand pat, holds a four-flush or four-card straight draw whole, and otherwise holds pairs/trips and jacks-or-better. `next` starts a fresh run on the next seed at any time (mid-run it abandons the current run); `reset` replays the same seed. The view tracks score and net chips, the return still needed to finish above five, a DANGER call on the final hand, a short stack, or a draw that would break a made hand, and a WIN CLINCHED call once losing out still finishes ahead. Discarding all five every hand on seed zero (`xxxxxxxxxx`) loses with three chips.
