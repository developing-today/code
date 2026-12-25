# Rent Affordability & Deposit Planner

[Open Rent Affordability](https://id-launchpad.developing-today.workers.dev/try/#rent-affordability) or enter `rent 60000 30 1 200 400`. A $60,000 yearly income at the 30% rule gives a $1,500.00 monthly rent ceiling ($60,000 x 30% / 12). The move-in total for that rent with a 1-month deposit and $200 of fees is $3,200.00 (first month + deposit + fees), and saving $400 a month reaches it in 8 months.

Enter yearly income in dollars (0.01-999999.99), a whole rent-rule percentage (1-100), a deposit in whole months of rent (0-12), fees in dollars (0-999999.99), and a monthly saving in dollars (0.01-999999.99). The ceiling rounds down to the cent; the savings timeline rounds up to whole months. Add extra deposit months if your lease also prepays the last month.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

## Challenge mode

Type `challenge` (or tap `[Challenge]`) for a 5-round arcade game with escalating, deterministic scenarios: a rent ceiling, a move-in total, months to save, then exact-to-the-cent move-in totals. Answer each round with `answer <amount>` (e.g. `answer 1200`, `answer 10499.99`). A correct answer scores 100 x round plus a 25-point-per-streak bonus; a wrong answer loses the round, resets your streak and costs 50 points (`DANGER` feedback shows the correct amount). `hint` costs 30 points, `next` escalates to the following round (it refuses mid-round), and finishing round 5 gives an overall grade (S/A/B/C/D; a flawless run scores 1750 for grade S). The view shows a goal/score line and a `[Challenge] [Next] [Hint] [Help] [Reset]` button row. Challenge state is encoded in the snapshot as a canonical `challenge <round> <score> <streak> <wins> <phase>` suffix (omitted while idle), so snapshots round-trip mid-game and legacy snapshots still restore; the calculator itself is unchanged.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Platforms & build

Declared in `app.toml` (`id = "rent-affordability"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/rent-affordability"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/rent-affordability-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Build & test:** From `pkgs/id/apps/rent-affordability/` inside `nix develop ./pkgs/id`:

```sh
roc test core/main.roc  # 31 inline expect checks in core/App.roc
bash program/build.sh   # outputs program/rent-affordability.wasm
bash web/build.sh       # outputs web/rent-affordability-web.wasm
bash stdio/build.sh     # outputs stdio/rent-affordability-stdio
```
