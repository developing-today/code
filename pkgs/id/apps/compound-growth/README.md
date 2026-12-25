# Compound Growth

Project a balance growing at a yearly rate, with an optional contribution at the end of each year. $10,000 at 7% for 10 years grows to $19,671.51; the panel also shows how much was put in, the growth, a year-by-year table, and the doubling time next to the Rule of 72 (at 8%, about 9.01 years against 72 / 8 = 9.00).

Enter `grow 10000 7 10` on the line-based host, or `grow 1000 10 3 100` to add $100 at the end of each year. The `example`, `help` and `reset` commands work across hosts.

Enter a starting balance and a yearly contribution from $0 to $999999.99 (at least one above $0), a yearly rate from 0 to 100 percent with up to two decimals, and 1 to 50 whole years. Interest compounds once a year. Balances are exact: the app keeps the whole fraction in integers and rounds each year-end balance to the cent once, so no rounding builds up from year to year. Doubling time comes from a fixed-point logarithm. Unlike Savings Goal, it never solves for a deposit. It makes no transfers or network requests.

## Platforms and manifest

Declared in `app.toml` (`id = "compound-growth"`, `name = "Compound Growth"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/compound-growth"`
- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/compound-growth-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, capabilities & tests:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` in `core/App.roc` (`33` inline `expect` tests)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/compound-growth/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/compound-growth/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compound-growth/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compound-growth/stdio/build.sh
node pkgs/id/apps/compound-growth/test-web.mjs
```
