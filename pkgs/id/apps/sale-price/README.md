# Sale Price

[Open Sale Price](https://id-launchpad.developing-today.workers.dev/try/#sale-price) to estimate a checkout total. Enter an original price, the percentage off, and the applicable sales tax percentage. You can use zero for either rate.

On a line-based host, try `sale 80 25 5.5`. A 25% discount saves $20.00 on an $80.00 item. A 5.5% tax adds $3.30 to the discounted price, bringing the total to $63.30.

Use a dollar price from 0 to 999999.99 and percentages from 0 to 100, each with up to two decimal places. The app rounds the discount and tax separately to cents, with half cents rounded up. Local tax and store rules may differ.

Use `example` to try the sample or `reset` to clear the calculation. A saved copy stores the last valid inputs and recomputes the result on open. All calculations are local.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Platforms and build

Declared in `app.toml` (`id = "sale-price"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/sale-price"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/sale-price-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Build & test:** From `pkgs/id/apps/sale-price/` inside `nix develop ./pkgs/id`:

```sh
roc test core/main.roc  # 31 inline expect checks in core/App.roc
bash program/build.sh   # outputs program/sale-price.wasm
bash web/build.sh       # outputs web/sale-price-web.wasm
bash stdio/build.sh     # outputs stdio/sale-price-stdio
node test-web.mjs
```

## Arcade pass (2026-12-24, lane TX)

An arcade-quarter challenge mode sits alongside the calculator; with no challenge active the calculator, workspace, and saved snapshot format are exactly as before. The view declares a `[Challenge] [Hint] [Next] [Example] [Help] [Reset]` button row (buttons send the lowercase word) and a goal line: clear all 5 challenge rounds by entering each exact total.

- `challenge` starts round 1 with 3 lives and score 0. Each round prompts with a price, discount, and tax, e.g. `Challenge round 1/5 Score 0 Lives 3: $80.00 at 25.00% off + 5.50% tax - enter: answer <total>`. The five deterministic rounds are $80.00/25%/5.5% (total $63.30), $120.00/30%/8% ($90.72), $49.99/20%/6.25% ($42.49), $199.50/40%/7.5% ($128.68), and $75.25/15%/9.75% ($70.20), using the same round-each-line-to-cents rule as the calculator.
- `answer <total>` checks the exact total. A correct answer scores +100 plus a round bonus (+10 per round past the first) and a streak bonus (+10 per consecutive correct answer), then advances. A wrong answer loses a life and says whether it was too high or too low, with a `DANGER: 1 life left!` warning at one life; a malformed answer costs no life. Losing all 3 lives shows the lose banner, and `next` or `challenge` restarts.
- `hint` reveals the sale-price subtotal (before tax) for -25 points, floored at 0; each hint is charged.
- Clearing all five rounds shows the win banner with a grade (S/A/B/C from points earned that set and lives left; a perfect run scores 700 for an S). `next` then starts a harder set — every round's price, discount, and tax lift a little (capped at the fifth set) — with the score banked; `challenge` restarts from set 1 at score 0. `next` during a round just re-prompts.
- Challenge commands never touch the workspace history. A normal `sale` command during a challenge keeps the challenge state, and presets saved mid-challenge restore it. Snapshots are unchanged when no challenge is active (`sale 80.00 25.00 5.50`); an active challenge appends its state (`... challenge <set> <round> <score> <lives> <phase> <streak> <banked>`, or that suffix alone when no calculation exists) and restore parses it back. Records include the challenge round and score while a challenge is active.
