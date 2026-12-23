# Loan & Debt Snowball-vs-Avalanche Amortizer

Work out what a loan costs each month, see its schedule, and compare two ways
of paying off several debts at once. Every amount is in exact cents.

```text
loan 1000 12% 12
```

gives a payment of $88.85 a month, a last payment of $88.84, and $66.19 of
interest in total. Twenty-four months or fewer show a line a month; longer
loans show a line a year.

The payment is the smallest whole-cent amount that pays the loan off within
its term, and the last payment is whatever is left. Each month's interest is
the balance times APR ÷ 12, rounded half up to the cent.

## Several debts

```text
debt card 5000 24.99% 150
debt loan 1200 7% 60
debt store 800 19.99% 35
budget 600
```

Each month every debt gets its interest, then its minimum, and the rest of the
budget goes to one debt at a time:

- **Avalanche:** highest APR first, so it usually pays the least interest.
- **Snowball:** smallest balance first, so the first debt goes soonest.

For the debts above both finish in 14 months, and avalanche saves $152.21 in
interest.

| Command                                  | What it does                                  |
| ---------------------------------------- | --------------------------------------------- |
| `loan <amount> <APR%> <months>`          | Sets the loan, 1 to 600 months.               |
| `debt <name> <balance> <APR%> <minimum>` | Adds a debt, or replaces one of the same name |
| `drop <name>`                            | Removes a debt.                               |
| `budget <amount>`                        | Sets the monthly amount for all debts.        |
| `start <YYYY-MM>` / `start none`         | Dates the first payment (years 1900–2999).    |
| `schedule` / `debts`                     | Switches between the loan and the debts.      |
| `example` / `help` / `reset`             | Loads the worked example, shows help, or resets. |

Amounts go up to $5,000,000.00 (loan principal, debt balances, and debt minimums must be above $0), APRs run from 0% to 99.999% with up to three decimals, debt names accept 1 to 24 ASCII letters, digits, `-`, or `_`, up to 12 debts can be compared at once, and payoff simulations stop after a 1,200-month (100-year) horizon. Single-line commands are capped at 512 bytes; invalid or multi-line input leaves state unchanged.

## Platform contract and snapshots

`app.toml` registers `loan-debt-amortizer` on `/loan-debt-amortizer` (`mode = "adapter"`) for `roc-world`, `roc-web-wasm` (`wasm_bundle = "web/loan-debt-amortizer-web.wasm"`), and `roc-stdio` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`. `wants` returns `"{}"` and `records` emits `Panel.records` for the current panel.

`snapshot` serializes state in a multi-line `loan-debt-amortizer 1` format (`loan none` or `loan <principal_cents> <apr_thousandths> <months>`, `budget <cents>`, `start none|<month_index>`, `view schedule|debts`, `ok 0|1`, `message <text>`, followed by `debt <name> <balance_cents> <apr_thousandths> <min_cents>` lines). `restore` validates every field and range, requires exact round-trip equality with `snapshot`, and falls back to `init(0)` otherwise.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/loan-debt-amortizer/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/loan-debt-amortizer/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loan-debt-amortizer/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loan-debt-amortizer/stdio/build.sh
node pkgs/id/apps/loan-debt-amortizer/test-web.mjs
```

`core/App.roc` includes 27 inline `expect` tests. The build scripts emit `program/loan-debt-amortizer.wasm`, `web/loan-debt-amortizer-web.wasm`, and `stdio/loan-debt-amortizer-stdio`; `test-web.mjs` checks the web WASM build against an independent BigInt model.
