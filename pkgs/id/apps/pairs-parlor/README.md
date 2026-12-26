# Pairs Parlor

Rose and Teal share one screen. Remember the six pairs of calling cards and claim the most before the salon closes. Rose opens. Inputs from all participants control the active seat. This is a local hotseat game.

Move with `w`, `a`, `s`, `d`. The cursor wraps within each row and column. Press `x` to flip a hidden card, then choose a second. Identical cards give one point and another turn. Their spaces stay empty. After a miss both faces remain visible until someone presses `x` to cover them and change seats. Moving during review or choosing an empty space does nothing.

Play ends after six pairs or 36 attempts. Higher score wins, equal scores draw. `reset` restores the same deal. The low six seed bits select the teaching layout or a shuffled table. The P2 save records every accepted reveal and handoff, including a review in progress, in at most 329 bytes. The game hides unrevealed faces on screen. It does not conceal the deal from someone inspecting the seed or source.

For seed zero, send the following groups in succession. Each group collects one pair for Rose.

| Pair | Keys      |
| ---- | --------- |
| AD   | `xdssx`   |
| 3S   | `wwxsax`  |
| 8C   | `ddwxssx` |
| QH   | `wwdxsax` |
| 2D   | `axddsx`  |
| 5C   | `wxdsx`   |

The final score is Rose 6, Teal 0 in six attempts.

## Platforms and build

`app.toml` (`id = "pairs-parlor"`, `name = "Pairs Parlor"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/pairs-parlor`) declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/pairs-parlor-web.wasm"` (`game/Game.roc` returns `wants = |_m| "{}"` and includes 18 inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Arcade pass (lane RJ): matched pairs pay 100 pts plus 25 per streak step (points break a pairs tie), pairs/turns-left and closing/streak warnings in view, arrows + enter/space aliases, button row in view, and `next` after a result deals the next seed. Points/streak are derived from the P2 journal on restore, so old saves still load.
