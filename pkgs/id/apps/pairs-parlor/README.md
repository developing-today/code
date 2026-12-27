# Pairs Parlor

Solo arcade: you are Rose, the CPU plays Teal with a memory of every card you have revealed, so a miss that exposes a mate is punished. Remember the six pairs of calling cards and claim the most before the salon closes. Rose opens.

Move with `w`, `a`, `s`, `d` (or arrows); the cursor wraps within each row and column. Press `x` (or enter/space) to flip a hidden card, then choose a second. Identical cards pay points (100 plus 25 per streak step, points break a pairs tie) and give another turn; their spaces stay empty. After a miss both faces remain visible until `x` hands over. The CPU replies at once and chains its own matches. The view's `Buttons:` row lists the verbatim lowercase commands that fire in the current state; junk or inapplicable input is a loud `ERROR` and changes nothing.

`hint` names only the mate cell of your pick (or of the card under the cursor), never a face. Hints are capped per deal (3/2/1/0/0 by level) and each adds priced debt (capped at 9, docking score and grade) that survives `reset`, `quit`, `next`, and restore. `quit` forfeits to Teal at grade F. Play ends after six pairs or the level's turn limit (36 down to 24); a win escalates the level on `next`/`reset`, a loss eases it. `reset` and `next` always deal an attempt-salted variant, never the identical layout, and escaping a started deal by `reset` adds debt. The low six seed bits select the teaching layout or a shuffled table. The game hides unrevealed faces on screen; it does not conceal the deal from someone inspecting the seed or source.

Saves are legacy P2 (byte-identical while level/attempt/debt/hints/forfeit/message are all default, so old saves still load) or P3 carrying those fields ahead of the same journal; forged header values are bounds-checked and rejected. CPU flips are not journaled: replaying your journal re-derives them deterministically.

## Platforms and build

`app.toml` declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) at route `/pairs-parlor` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/pairs-parlor-web.wasm"` (`game/Game.roc` returns `wants = |_m| "{}"` and includes inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Arcade pass (lane RJ): matched pairs pay 100 pts plus 25 per streak step (points break a pairs tie), pairs/turns-left and closing/streak warnings in view, arrows + enter/space aliases, button row in view, and `next` after a result deals the next seed. Points/streak are derived from the P2 journal on restore, so old saves still load.

Arcade-quarter second pass (lane AAP tranche JL): state-aware verbatim lowercase buttons, loud ERROR on junk/inapplicable input with zero change (CPU never moves on junk), priced capped hint debt surviving reset/quit/next/restore, quit forfeits at grade F, attempt-salted variant re-deals (escaping a started deal adds debt), win escalates / loss eases the level (turn limit and hint allowance), GOAL/DANGER/SCORE/GRADE lines, P3 snapshots with bounds-checked headers while P2 stays byte-identical at defaults, and the seed-zero solution tape removed from this README.
