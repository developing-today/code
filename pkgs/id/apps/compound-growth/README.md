# Compound Growth

Project a balance growing at a yearly rate, with an optional contribution at the end of each year. $10,000 at 7% for 10 years grows to $19,671.51; the panel also shows how much was put in, the growth, a year-by-year table, and the doubling time next to the Rule of 72 (at 8%, about 9.01 years against 72 / 8 = 9.00).

Enter `grow 10000 7 10` on the line-based host, or `grow 1000 10 3 100` to add $100 at the end of each year. The `example`, `help` and `reset` commands work across hosts.

Enter a starting balance and a yearly contribution from $0 to $999999.99 (at least one above $0), a yearly rate from 0 to 100 percent with up to two decimals, and 1 to 50 whole years. Interest compounds once a year. Balances are exact: the app keeps the whole fraction in integers and rounds each year-end balance to the cent once, so no rounding builds up from year to year. Doubling time comes from a fixed-point logarithm. Unlike Savings Goal, it never solves for a deposit. It makes no transfers or network requests.

## Challenge mode

Type `challenge` (or press `[Challenge]` in the button row `[Challenge] [Hint] [Undo] [Next] [Reset] [Help]` shown under the panel) to play: each level hides a secret yearly contribution, rate and term that grow a fixed starting balance to a target amount. Level 1 asks you to reach $1,552.56 from $1,000.00 in 7 moves, landing within 5% of the target. Submit `guess <yearly> <rate> <years>` (yearly $0–$1,000, rate 0–20%, 1–20 years); each legal guess spends a move and reports how far under or over the target you landed, with danger and last-chance warnings as moves run out. Winning banks `100 × level + 25 × moves left` points, minus hint costs; running out of moves loses and reveals the secret. `hint` reveals the secret term, then rate, then yearly contribution, for 30 points each; `undo` takes back your last guess (hint costs stay spent); `next` starts a harder level after a win — fewer moves and a tighter tolerance, down to 3 moves within 1% — keeping your banked score; `restart` retries the current level, `giveup` concedes it, `score` reports the live score, and `reset` clears everything. Aliases such as `play`, `try`, `clue` and `retry`, plus the button labels themselves, canonicalise to the same commands. The calculator keeps working mid-game without spending a move, calculator-only snapshots keep the legacy `grow ...` form, and legacy snapshots still restore.

## Platforms and manifest

Declared in `app.toml` (`id = "compound-growth"`, `name = "Compound Growth"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/compound-growth"`
- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/compound-growth-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, capabilities & tests:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` in `core/App.roc` (`63` inline `expect` tests)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/compound-growth/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/compound-growth/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compound-growth/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compound-growth/stdio/build.sh
node pkgs/id/apps/compound-growth/test-web.mjs
```
