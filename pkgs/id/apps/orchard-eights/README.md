# Orchard Eights

Empty your basket before the fox does. The 24-card pack has A, 2, 3, 4, 5 and 8 in hearts H, diamonds D, clubs C and spades S. Each side receives five cards. One card opens the discard pile and thirteen remain to draw.

Use `a` and `d` to move, then `x` to play a card of the same rank or active suit. An eight is wild. Press `w` to cycle its declared suit **before** playing it. An opening eight uses its printed suit. If no card fits, press `z` to draw one and surrender the turn. With an empty stock this passes instead. The fox prefers an ordinary match, saves eights and calls the suit of its next card.

No reshuffle occurs. When both sides are blocked, fewer cards wins and a tie is a draw. A win earns 100 plus ten per fox card and one per undrawn card. `reset` replays the same deal.

The low six seed bits choose a teaching deal or a shuffled pack. Seed zero takes `xxxxx` to win on turn five with 123 points. The fox retains one card. The hidden opposing hand and stock belong to the local simulation. This is solo play. The E2 save journals accepted plays, draws and passes. At most 23 cards can be played, 13 drawn and one final mutual pass recorded. A player pass before a fox play consumes one of those plays. Cursor and wild selection cost no journal space.

## Platforms and build

`app.toml` declares `id = "orchard-eights"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/orchard-eights"`), all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/orchard-eights-web.wasm"`, `purity = "pure"`, and `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"` and includes 19 inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
