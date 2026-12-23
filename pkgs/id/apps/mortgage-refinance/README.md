# Mortgage Refinance

Compare your mortgage payment now with the payment after refinancing, and see the month in which the lower payment wins back the closing costs. A $300,000 balance at 7% over 30 years costs $1,995.91 a month. Refinanced to 6% over 30 years it costs $1,798.65, which is $197.26 less, so $6,000 of closing costs are covered in month 31.

## Host & Manifest Contract

From `app.toml`:

- **App ID / Route:** `mortgage-refinance` at `/mortgage-refinance`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default surface / Line mode:** `semantic`, `line_mode = true`
- **Purity / Permissions:** `pure`, `permissions = []` (no network or filesystem access; `wants` returns `"{}"`)

## Commands & Input Limits

Commands are single-line inputs up to **160 UTF-8 bytes** (`Commands.read(raw, 160)`). Multi-line input, oversized input, or invalid arguments set `ok = false` and preserve the previous result.

- `refi <balance> <old_rate> <new_rate> <closing_costs> [years_left] [new_years]` — compares the current loan against the refinanced loan (for example, `refi 300000 7 6 6000` or `refi 300000 7 6 6000 25 30`). `years_left` defaults to `30`, and `new_years` defaults to `years_left`.
- `example` — runs `refi 300000 7 6 6000`.
- `reset` — resets to the initial empty state (`init(0)`).
- `help` — displays usage guidance while keeping the current result.

| Result line | What it means |
| --- | --- |
| `Now` / `After` | Level monthly principal-and-interest payment for each loan. |
| `Saves` / `Costs` / `stays the same` | Monthly payment difference between the two loans. |
| Break-even line | First month in which cumulative monthly savings cover closing costs (`ceil(costs / monthly_savings)`), or an explicit message when closing costs are `$0`, the new payment is not lower, or break-even exceeds the new loan term. |
| `All payments` | Sum of all monthly payments for each loan, with closing costs added to the new loan total. |

## Ranges, Parsing & Formulas

- **Balances & closing costs:** Balance from `$1` to `$10,000,000` and closing costs from `$0` to `$1,000,000`, each accepting up to 2 decimal places; `$` and `,` characters are stripped before parsing.
- **Rates & terms:** Yearly rates from `0%` to `25%` with up to 3 decimal places; loan terms from `1` to `50` whole years.
- **Scope:** Both loans are fixed-rate with monthly principal-and-interest payments; property taxes, insurance, and mortgage insurance are excluded, and closing costs are not rolled into the new loan balance. Extending the new term can lower the monthly payment while increasing total payments.
- **Payment calculation:** For non-zero rates, monthly payment uses `balance × r / (1 − (1 + r)^−n)` with `r = yearly_rate / 12`; the `(1 + r)^−n` factor is accumulated month by month in Roc `Dec` (18 decimal places) and rounded half up to the cent once. At `0%`, the monthly payment is `balance / months` rounded half up to the cent (`(2 * cents + months) / (2 * months)`). Total payments multiply the rounded monthly payment by the number of months, so they may differ by a few cents from a lender's amortization schedule that adjusts the final payment.

## Persistence

- `snapshot` emits the last accepted `refi ...` command string (or `""` before any calculation).
- `restore` replays only strings prefixed with `refi `, falling back to `init(0)` otherwise.
