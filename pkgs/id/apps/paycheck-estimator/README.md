# Paycheck & Withholding Estimator

Estimate gross and net pay per cheque and per year from a salary, a per-cheque wage or an hourly rate, using flat withholding rates that you enter. `salary 80000 biweekly` then `withhold 22` reads "Gross: $3,076.92 a cheque, $80,000.00 a year" and "Net: $2,400.00 a cheque, $62,400.00 a year".

Commands work the same on every host:

- `salary 80000 biweekly` sets yearly pay, `wage 1000 weekly` sets gross pay per cheque, and `hourly 25 40 monthly` sets an hourly rate and hours a week, counted over 52 weeks. The period is optional and keeps the last one.
- `paid semimonthly` changes how often you are paid: weekly (52), biweekly or fortnightly (26), semimonthly or twice-monthly (24), monthly (12), quarterly (4) or annually (1).
- `withhold 22` sets a combined rate, and `withhold federal 12` or `withhold fica 7.65%` adds or replaces a named one. Up to 8 rates fit, and together they stay at or below 100 percent.
- `drop fica` removes a rate and `clear` removes them all.
- `example`, `reset` and `help`.

All money is in whole cents. Each cheque rounds half up to the cent, and so does each rate's share of a cheque and of the year, so the app notes when the cheques add up to a little more or less than the yearly figure. Rates are the ones you enter: the app knows no tax tables, and its figures are an estimate, not tax advice. It makes no network requests.

## Platforms and manifest

Declared in `app.toml` (`id = "paycheck-estimator"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/paycheck-estimator"`):

- **Supported platforms (8):** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/paycheck-estimator-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & execution:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"`)

## Build and test

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 22 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/paycheck-estimator/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/paycheck-estimator/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paycheck-estimator/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paycheck-estimator/stdio/build.sh
node pkgs/id/apps/paycheck-estimator/test-web.mjs
```

## Challenge mode

`challenge` (or `challenge <seed>`) starts a seeded 9-round arcade quiz:
level 1 gross pay per cheque from a salary and pay period, level 2 net
pay after a withholding percentage, level 3 yearly gross from an hourly
wage. Answer in whole dollars like `answer 2000` (`$` and commas are
ignored). Correct answers pay 50 + 50 per level plus a streak bonus; the
goal is 600 points with 3 lives. `hint` costs 25 points once per round,
`next` skips a round (after the end it starts the next seed), `restart`
retries the seed, and `guess` is an alias for `answer`. The view declares
a `[Challenge] [Hint] [Next] [Help]` button row for the default-controls
deck, auto text box and Quake terminal. With no challenge running the
snapshot is exactly the legacy form; a challenge snapshot prefixes its
numeric state (`challenge-state …`) ahead of the same legacy text, and
legacy snapshots restore unchanged.
