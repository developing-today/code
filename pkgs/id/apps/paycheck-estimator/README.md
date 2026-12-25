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
