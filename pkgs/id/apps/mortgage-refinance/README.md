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

Payments use the standard formula balance × r / (1 − (1 + r)^−n) with r the yearly rate over 12. The factor is built month by month in Roc `Dec` (18 decimal places) and the payment is rounded half up to the cent once. The totals multiply that rounded payment by the number of months, so they can differ by a few cents from a lender's schedule, which adjusts the final payment. It makes no network requests.

## Platforms and build

Declared in `app.toml` (`id = "mortgage-refinance"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/mortgage-refinance"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/mortgage-refinance-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 32 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
