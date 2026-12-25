# Orchard Eights

**Goal: empty your hand before the fox empties theirs.** The 24-card pack has A, 2, 3, 4, 5 and 8 in hearts H, diamonds D, clubs C and spades S. Each side receives five cards. One card opens the discard pile and thirteen remain to draw. The view always shows the goal, the top card and active suit, both hand sizes, the stock, your streak and score, and a status line — including a **DANGER** warning when the fox is down to two cards or fewer, or when the stock is empty and a mutual block would leave you holding at least as many cards as the fox.

## Controls

Every surface — keys, the text box / terminal, and the declared button row `[<] [>] [Suit] [Play] [Draw] [Hint] [Next] [Reset] [Help]` (tap a card to select it, tap the row to act) — drives the same actions. Text commands are case-insensitive.

| Action | Keys | Text / button |
| --- | --- | --- |
| Move selection | `a` / `d` | `left` / `right`, `[<]` / `[>]` |
| Play selected card | `x` | `play`, `[Play]` |
| Cycle the suit an 8 will call | `w` | `suit` / `call`, `[Suit]` |
| Draw (or pass) when blocked | `z` | `draw` / `pass`, `[Draw]` |
| Hint | `h` | `hint`, `[Hint]` |
| Next deal | `n` | `next` / `new` / `continue`, `[Next]` |
| Replay this deal | `r` | `reset` / `restart` / `replay`, `[Reset]` |
| Help | `?` | `help` / `commands`, `[Help]` |

Play a card of the same rank or the active suit (`*` marks playable cards, `>` the selection). An eight is wild: cycle its declared suit with `w`/`[Suit]` **before** playing it. An opening eight uses its printed suit. If no card fits, `z`/`[Draw]` draws one and surrenders the turn; with an empty stock it passes instead. The fox prefers an ordinary match, saves eights and calls the suit of its next card.

**Hint** moves the cursor onto a suggested card and explains it: an ordinary match first (saving your eight), otherwise the wild with the suit most of your hand holds, otherwise draw/pass. It also repeats the DANGER warning when the fox is about to go out.

Invalid input explains itself and costs nothing: playing a card that does not fit, drawing while a playable card exists, or typing an unknown command shows why in the reply line, with no turn, journal entry or points spent.

## Scoring and endings

Each play scores at once: 10 points, +15 for a wild eight, +5 once your streak reaches three; drawing or passing resets the streak. The reply line shows each exchange with its points (`You 2H +10; Fox 2D`). A win adds 100 plus ten per fox card and one per undrawn card. No reshuffle occurs: when both sides are blocked, fewer cards wins and a tie is a draw.

Win, lose and draw are all reachable, and none is a dead end: the status line offers **[Next]** for the next deal (seed + 1, so the teaching deal gives way to shuffled packs) or **[Reset]** to replay the same deal. Both also work mid-game if you want to skip or restart a deal.

The low six seed bits choose a teaching deal or a shuffled pack. Seed zero takes `xxxxx` to win on turn five with 203 points (80 from plays, 123 win bonus), the fox retaining one card; `xxxaxz` wastes the wild early and loses on turn five as the fox goes out. The hidden opposing hand and stock belong to the local simulation. This is solo play.

The E2 save journals accepted plays, draws and passes, with the deal, cursor and wild call in its header; legacy E2 snapshots restore unchanged. At most 23 cards can be played, 13 drawn and one final mutual pass recorded. A player pass before a fox play consumes one of those plays. Cursor and wild selection cost no journal space, and the hint's suggested cursor rides in the header, so it survives a restore. Reply text (help, hints, invalid-input explanations) is transient feedback and is not journalled.

## Platforms and build

`app.toml` declares `id = "orchard-eights"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/orchard-eights"`), all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/orchard-eights-web.wasm"`, `purity = "pure"`, and `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"` and includes 38 inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
