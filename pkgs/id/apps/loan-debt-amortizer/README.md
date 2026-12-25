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
| `loan <amount> <APR%> <months>`          | Sets the loan, up to 600 months.              |
| `debt <name> <balance> <APR%> <minimum>` | Adds a debt, or replaces one of the same name |
| `drop <name>`                            | Removes a debt.                               |
| `budget <amount>`                        | Sets the monthly amount for all debts.        |
| `start <YYYY-MM>` / `start none`         | Dates the first payment.                      |
| `schedule` / `debts`                     | Switches between the loan and the debts.      |
| `challenge`                              | Starts or resumes a level; retries a lost one. |
| `pay <amount>` / `pay max`               | Pays one month of the challenge debt.         |
| `hint` / `undo` / `next` / `restart`     | Hint (-50), take back a month, next level, do-over. |

Amounts go up to $5,000,000, APRs up to 99.999% with three decimals.

## Challenge mode

`challenge` starts a seeded level: level 1 owes $600 at 12% APR, and each
`pay <amount>` is one month (interest first, at most the $150 monthly
budget). Clear the debt within 6 months and $30 of interest to win.
Score starts at 1000 (100 more per level after the first) and drops
each month for time and interest; a win
adds bonuses for months and interest to spare and banks the total.
Dawdling loses: break the interest cap, run out of months, or reach a
balance the full budget can no longer clear in time, and the level is
lost (danger and last-chance warnings flag the approach). `hint` costs
50 points and names the smallest monthly payment that still clears the
level; `undo` takes back the last month, even after a loss, but does
not refund a hint. `next` after a win raises the level — $100 more
owed at 3 points more APR (capped at 36%), and from level 3 the budget
and interest cap grow more slowly than the balance, so more of the
budget must be paid each level — with the banked score kept.
`challenge` mid-level only resumes it; `restart` is the deliberate
do-over (a won level cannot be restarted and re-banked). The
calculator keeps working mid-level, and loading the `example` debts
keeps the level too. Commands are case-insensitive. Aliases `play`,
`payment`, `tip`, `back` and `retry` mean the same as `challenge`,
`pay`, `hint`, `undo` and `challenge`. The view declares its buttons,
each label a verbatim command:
`[challenge] [pay max] [hint] [undo] [next] [restart] [reset] [help]`.

## Manifest and platforms

`app.toml` declares `id = "loan-debt-amortizer"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/loan-debt-amortizer`.

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and input:** `default_surface = "semantic"`, `line_mode = true`
- **Web bundle:** `web/loan-debt-amortizer-web.wasm`
- **Purity and permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:78` returns `wants = |_model| "{}"`)

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/loan-debt-amortizer/core/main.roc
bash apps/loan-debt-amortizer/program/build.sh
bash apps/loan-debt-amortizer/web/build.sh
bash apps/loan-debt-amortizer/stdio/build.sh
node apps/loan-debt-amortizer/test-web.mjs
```

`core/App.roc` contains 64 `expect` checks.
