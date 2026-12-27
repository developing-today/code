# Cairn

A game about height and control on a four-by-four ridge. Solo by default: you play X and the CPU plays O. Toggle `[cpu]` before the first build for two-player hotseat sharing the cursor; the toggle locks once stones are down, so it cannot be used to dodge a CPU move mid-match. X starts, and each side builds six times (12 builds total).

**GOAL:** outscore the other side after 12 builds. You score the height of every pile you control, plus two points for the tallest total in each row and column (tied lines pay neither player; markers on the right and bottom show who holds each line). The view breaks the score into stones, line points and hint debt. A height-three summit is permanent. The result carries an arcade grade (S/A/B/C for a win by margin, D/F for a solo loss), lowered by hint debt and undos spent.

- **WASD** (or `up`/`down`/`left`/`right`, or a coordinate like `b3`) moves the shared cursor one square.
- **X** (`build`/`place`/`enter`/`space`) adds one stone to empty land or your own pile. To capture an opponent's pile, use **X** with a friendly orthogonal neighbour at least as high as the target; diagonals do not count. The new stone gives you the entire stack.
- **Z** (`double`) adds two stones at once. Each side can do this once, on an empty square or their own single stone. Doubles cannot capture.
- **Hint** (`h`) parks the cursor on the best immediate build and says whether to build or double — but it is paid: one point of debt per hint, at most two per side per match, charged before the answer is shown and never refunded by undo or a mid-match reset.
- **Undo** takes back the last turn (a full round against the CPU), at most three times per match, and does not refund hints.
- **Reset** restarts the board preserving the setup (CPU/hotseat, level, seed); mid-match it also keeps hint debt and undos spent, so it is not a refund loop. **Next** unlocks after a result and escalates: the level rises (to a cap of 5), the seed advances, and the setup is preserved. Level 1 CPU is greedy best-swing; from level 2 it subtracts your best reply, and from level 3 it also prizes summits and captures. The seed (normalised mod 1000) sets the starting cursor and rotates CPU/hint tie-breaking, so seeds genuinely play differently.
- A **DANGER** line warns when the opponent can capture one of your piles or raise a permanent summit next turn, or when you trail in the last builds. Every command, accepted or rejected, leaves a notice — unknown words, extra words (`reset junk` does not wipe anything), edge moves, unsupported captures, locked summits, spent doubles, early `next`, capped hints/undos and post-match builds are all answered, never silent.

Controls are declared in the view as a state-aware row whose labels are exact commands, e.g. at the start `Buttons: [s] [d] [x] [z] [hint] [cpu] [help]` and after a result `Buttons: [undo] [reset] [next] [help]` — only buttons that do something right now are shown. Buttons, the text box and a terminal all drive the same commands: input is case-insensitive, one pair of brackets is stripped (`[BUILD]` works), and aliases canonicalise before anything reaches the move tape or a snapshot, so spelling never changes the saved state. One command per event.

Solo win against the level-1 CPU: `z x s s x x x s x` wins 28–2 (grade S); feeding it piles with `x a x d d z d x s a a a x s x` loses 0–28 (grade F). A complete hotseat match: `c z s x w x s x w d x s a x w d x s x w x s x w d x s a x` — X earns 11 and O earns 8.

Snapshots replay at most 12 moves and preserve the shared cursor. Legacy C1 (hotseat) and C2 (CPU flag) snapshots restore exactly as before and re-save byte-identically whenever the newer state is at its defaults. C3 is additive only, appending level, hint counts, undos, notice and seed. Restore replays the move tape and demands the canonical re-save match, so illegal histories and forged fields (inflated hints/undos, out-of-range level/notice, a CPU match left waiting on O) are rejected with a notice instead of trusted.

## Platforms and build

`app.toml` declares app ID `cairn` (`name = "Cairn"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/cairn` (`mode = "adapter"`, `wasm_bundle = "web/cairn-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). `game/Game.roc` emits `wants = |_m| "{}"` and carries 41 inline `expect` checks, including solo win and loss played to completion, button/alias/case/bracket input, invalid and extra-word input, hint/undo/reset refund loops, seed handling, CPU escalation, the DANGER warning, and forged-snapshot rejection.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
