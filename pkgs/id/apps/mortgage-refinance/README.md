# Mortgage Refinance

Compare your mortgage payment now with the payment after refinancing, and see the month in which the lower payment wins back the closing costs. A $300,000 balance at 7% over 30 years costs $1,995.91 a month. Refinanced to 6% over 30 years it costs $1,798.65, which is $197.26 less, so $6,000 of closing costs are covered in month 31.

Enter `refi 300000 7 6 6000`: the balance, the current yearly rate, the new yearly rate and the closing costs. Add the years left on the current loan and the new loan's term, like `refi 300000 7 6 6000 25 30`. The years left default to 30, and the new term defaults to the years left. Amounts may have a leading `$` and thousands commas. The `example`, `help` and `reset` commands work across hosts.

| Result line    | What it means                                                                              |
| -------------- | ------------------------------------------------------------------------------------------ |
| Now / After    | The level monthly payment of principal and interest for each loan.                         |
| Saves or Costs | The difference between the two payments.                                                   |
| Breaks even    | The first month in which the monthly savings added up cover the closing costs.             |
| All payments   | Every monthly payment added up for each loan, with the closing costs added to the new one. |

Balances run from $1 to $10,000,000, closing costs from $0 to $1,000,000, rates from 0% to 25% with up to 3 decimals, and terms from 1 to 50 whole years. Both loans are fixed-rate with monthly payments; property taxes, insurance and mortgage insurance are left out, and the new loan's balance does not include costs rolled into it. A longer new term can lower the payment and still cost more in total, which the last line shows.

## Challenge mode

Type `challenge` (or tap `[Challenge]`) to play for points. The button row is `[Challenge] [Pick 1] [Pick 2] [Pick 3] [Keep] [Hint] [Undo] [Next] [Reset] [Help] [Example]`, and every label works verbatim typed in the text box or terminal too. Each level shows a loan and three refinance offers plus keeping the current loan; pick one with `pick 1`, `pick 2`, `pick 3` or `keep` before your moves run out. The goal line states the target and moves left, and a DANGER line warns when one trap leaves you on your last chance. The goal is to save at least the level's target over the years you will stay in the house, judged on total cost over that horizon — every payment, the closing costs, and the balance still owed at the end — not on the monthly payment alone. One offer is sound, one hides huge closing costs behind the lowest rate, and one restarts the term clock so the payment drops while the balance barely moves; every fourth level no offer beats the target and keeping is the winning move. You start with 100 points; a wrong pick costs 25 points (or whatever you have left, stated honestly) and a move, `hint` costs 15 points once per level, names the best move, and is refused if you cannot cover it. Clearing a level banks an award that grows with the level, moves to spare, and how far past the target you land, with a grade from S (flawless: no hint, first pick) through A/B/C to F for a game over. `next` moves to a harder level (bigger balance and target, shorter horizon, fewer moves, offers rotated) or retries after a game over for half award. Because the information stays with you, undoing a pick or hint and resetting a level each cost a 15-point info fee: `undo` takes back the last successful command (typos and refused commands do not consume it), and `reset` restarts the current level from its starting stake minus 15, preserving level and retries, while `challenge` starts a fresh run. Aliases like `play`, `choose`, `clue`, `continue`, bare `1`–`4`/`a`–`d` and `pick a`–`pick d` work too, invalid input explains itself and costs nothing, and the calculator keeps working mid-game without disturbing the score. Game snapshots are versioned command history (`v2;challenge;pick 1`); older calculator snapshots like `refi 300000 7 6 6000` still restore as before.

Payments use the standard formula balance × r / (1 − (1 + r)^−n) with r the yearly rate over 12. The factor is built month by month in Roc `Dec` (18 decimal places) and the payment is rounded half up to the cent once. The totals multiply that rounded payment by the number of months, so they can differ by a few cents from a lender's schedule, which adjusts the final payment. It makes no network requests.

## Platforms and build

Declared in `app.toml` (`id = "mortgage-refinance"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/mortgage-refinance"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/mortgage-refinance-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 86 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
