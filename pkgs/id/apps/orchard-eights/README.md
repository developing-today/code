# Orchard Eights

**GOAL: empty your hand before the fox empties theirs. DANGER: the fox at two cards or fewer, or a mutual block holding more cards, loses.** The 24-card pack has A, 2, 3, 4, 5 and 8 in hearts H, diamonds D, clubs C and spades S. At level 1 each side receives five cards; one card opens the discard pile and thirteen remain to draw. The view always shows the goal and danger condition, the level and deal, the top card and active suit, both hand sizes, the stock, your streak, score, hint debt, hints left and retries, and a status line — including a **DANGER** warning when the fox is down to two cards or fewer, or when the stock is empty and a mutual block would leave you holding at least as many cards as the fox.

## Controls

Every surface — keys, the text box / terminal, and the state-aware **Buttons:** row (tap a card to select it, tap the row to act) — drives the same actions. Each Buttons label is exactly a command the parser accepts verbatim (for example `Buttons: < > suit play hint reset help` at the open), and only commands that are live right now are offered: `draw` only when blocked, `play` only when the selected card fits, `suit` only while you hold an 8, `hint` only while hints remain, and `next` only after a win or draw. Text commands are case-insensitive.

| Action                               | Keys      | Text / button                  |
| ------------------------------------ | --------- | ------------------------------ |
| Move selection                       | `a` / `d` | `left` / `right`, `<` / `>`    |
| Play selected card                   | `x`       | `play`                         |
| Cycle the suit an 8 will call        | `w`       | `suit` / `call`                |
| Draw (or pass) when blocked          | `z`       | `draw` / `pass`                |
| Hint                                 | `h`       | `hint`                         |
| Next deal (earned: win or draw only) | `n`       | `next` / `new` / `continue`    |
| Retry this deal                      | `r`       | `reset` / `restart` / `replay` |
| Help                                 | `?`       | `help` / `commands`            |

Play a card of the same rank or the active suit (`*` marks playable cards, `>` the selection). An eight is wild: cycle its declared suit with `w`/`suit` **before** playing it. An opening eight uses its printed suit. If no card fits, `z`/`draw` draws one and surrenders the turn; with an empty stock it passes instead. The fox prefers an ordinary match, saves eights and calls the suit of its next card.

**Hint** moves the cursor onto a suggested card and explains it: an ordinary match first (saving your eight), otherwise the wild with the suit most of your hand holds, otherwise draw/pass. It also repeats the DANGER warning when the fox is about to go out. Hints are capped at **three per deal** and charge escalating **debt — 5, then 15, then 30** — which is deducted from your score and survives reset, next, a loss and a snapshot restore, so the solver is never free and its cost cannot be shed.

Junk input is loud and free of side effects: an unknown command, extra arguments, an empty command, a command that is not live in the current state (including `next` before it is earned and any play after the game ends), playing a card that does not fit, or drawing while a playable card exists shows an `ERROR:` in the reply line, with no turn, journal entry, points or other state spent.

## Scoring, levels and endings

Each play scores at once: 10 points, +15 for a wild eight, +5 once your streak reaches three; drawing or passing resets the streak. The reply line shows each exchange with its points (`You 2H +10; Fox 2D`). A win adds 100 plus ten per fox card and one per undrawn card. Hint debt and five points per retry are then deducted (floored at zero), and the final score earns a grade: a win grades **S** at 200+, A at 175+, B at 150+, C at 120+, D at 90+, otherwise F; a draw grades at best C, a loss at best D. No reshuffle occurs: when both sides are blocked, fewer cards wins and a tie is a draw.

Win, lose and draw are all reachable, and none is a dead end — but progression is earned. **`next` works only after a win or a draw** (mid-deal or after a loss it is an error, so deals cannot be skipped or seed-shopped): a win advances to the next deal **one level up**, where you are dealt one extra card to shed while the fox still holds five (up to level 6); a draw advances at the same level. **`reset` retries the same deal** — one level easier after a loss, otherwise the same level — but the retry count rises and hint debt survives, so reset-farming and debt-shedding do not pay. Win and lose banners show the grade, and the Buttons row offers exactly the live continuations (`next reset help` after a win/draw, `reset help` after a loss).

The low six seed bits choose a teaching deal or a shuffled pack. The hidden opposing hand and stock belong to the local simulation and are never shown in the view or records. This is solo play.

The E2 save journals accepted plays, draws and passes, with the deal, cursor and wild call in its header; level, hint debt, hints used and retries ride in an additive `!xxxx` suffix that is present only when any of them is non-zero, so default-state snapshots are byte-identical to the legacy form and legacy E2 snapshots restore unchanged. Forged suffixes outside reachable bounds (level, debt, hints, retries) are rejected. At most 23 cards can be played, 13 drawn and one final mutual pass recorded. A player pass before a fox play consumes one of those plays. Cursor and wild selection cost no journal space, and the hint's suggested cursor rides in the header, so it survives a restore. Reply text (help, hints, error explanations) is transient feedback and is not journalled.

## Platforms and build

`app.toml` declares `id = "orchard-eights"`, `name = "Orchard Eights"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/orchard-eights"`), all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/orchard-eights-web.wasm"`, `purity = "pure"`, and `permissions = []` (`game/Game.roc:442` returns `wants = |_m| "{}"` and includes 54 inline `expect` tests).

From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/orchard-eights/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/orchard-eights/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orchard-eights/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orchard-eights/stdio/build.sh
```

## Host ABI & Platform Contracts

- **Canonical specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Platform bindings:**
  - `program/main.roc` binds `Game.program` (`game/Game.roc:24`) to `../../../examples/roc-world/platform.roc`.
  - `web/main.roc` binds `Game.program` (`game/Game.roc:24`) to `../../../examples/roc-web-wasm/platform.roc` (`wasm_bundle = "web/orchard-eights-web.wasm"`).
  - `stdio/main.roc` binds `Inspect.stdio(Game.program)` via `id-midway-kit` to `../../../examples/roc-stdio/platform.roc`.
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`):**
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"` and `permissions = []` match `wants` (`game/Game.roc:441-442`, `wants = |_m| "{}"`), with zero runtime capability requests and 54 inline `expect` checks in `game/Game.roc`.
