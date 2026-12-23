# Paycheck & Withholding Estimator

Estimate gross and net pay per cheque and per year from a salary, a per-cheque wage or an hourly rate, using flat withholding rates that you enter. `salary 80000 biweekly` then `withhold 22` reads "Gross: $3,076.92 a cheque, $80,000.00 a year" and "Net: $2,400.00 a cheque, $62,400.00 a year".

Commands work the same on every host:

- `salary 80000 biweekly` sets yearly pay, `wage 1000 weekly` sets gross pay per cheque, and `hourly 25 40 monthly` sets an hourly rate and hours a week, counted over 52 weeks. The period is optional and keeps the last one.
- `paid semimonthly` changes how often you are paid: weekly (52), biweekly or fortnightly (26), semimonthly or twice-monthly (24), monthly (12), quarterly (4) or annually (1).
- `withhold 22` sets a combined rate, and `withhold federal 12` or `withhold fica 7.65%` adds or replaces a named one. Up to 8 rates fit, and together they stay at or below 100 percent.
- `drop fica` removes a rate and `clear` removes them all.
- `example`, `reset` and `help`.

All money is in whole cents. Each cheque rounds half up to the cent, and so does each rate's share of a cheque and of the year, so the app notes when the cheques add up to a little more or less than the yearly figure. Rates are the ones you enter: the app knows no tax tables, and its figures are an estimate, not tax advice. It makes no network requests.

## Platforms & Capabilities

Declared in `app.toml` and `core/App.roc`:

- **Route:** `/paycheck-estimator`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`
- **Web WASM bundle:** `web/paycheck-estimator-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`)
- **Build & test scripts:** `program/build.sh`, `web/build.sh`, `stdio/build.sh`, `test-web.mjs`
