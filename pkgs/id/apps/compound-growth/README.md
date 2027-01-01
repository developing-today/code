# Compound Growth

Project a balance growing at a yearly rate, with an optional contribution at the end of each year. $10,000 at 7% for 10 years grows to $19,671.51; the panel also shows how much was put in, the growth, a year-by-year table, and the doubling time next to the Rule of 72 (at 8%, about 9.01 years against 72 / 8 = 9.00).

Enter `grow 10000 7 10` on the line-based host, or `grow 1000 10 3 100` to add $100 at the end of each year. The `example`, `help` and `reset` commands work across hosts.

Enter a starting balance and a yearly contribution from $0 to $999999.99 (at least one above $0), a yearly rate from 0 to 100 percent with up to two decimals, and 1 to 50 whole years. Interest compounds once a year. Balances are exact: the app keeps the whole fraction in integers and rounds each year-end balance to the cent once, so no rounding builds up from year to year. Doubling time comes from a fixed-point logarithm. Unlike Savings Goal, it never solves for a deposit. It makes no transfers or network requests.

## Challenge mode

Type `challenge` to play: each level hides a secret yearly contribution, rate and term that grow a fixed starting balance to a target amount, shown on the `Goal:` line. The secret is drawn from the host seed and the level, so it differs between sessions. Submit `guess <yearly> <rate> <years>` (yearly $0–$1,000, rate 0–20%, 1–20 years); each legal guess spends a move and reports how far under or over the target you landed, with danger and last-chance warnings as moves run out. Landing within the level tolerance wins and banks `100 × level + 25 × moves left` points, minus 30 per hint and 25 per retry, with a grade from S (at least 90% of the level maximum) down to F; running out of moves loses (grade F) and reveals the secret. `hint` reveals the secret term, then rate, then yearly contribution, for 30 points each, and is refused when the level can no longer pay for it; `undo` takes back your last guess but the move and any hint costs stay spent, so it cannot probe for free or resurrect a loss; `next` starts a harder level after a win — fewer moves and a tighter tolerance, down to 3 moves within 1% — keeping your banked score; `restart` and retrying after a loss draw a **new** secret with a 25-point retry penalty, so a hinted or revealed secret never replays; `giveup` (also `give up`) concedes, `score` reports the live score, and `reset` clears the game while keeping the seed. The calculator (`grow`/`example`) is locked during a challenge so it cannot be used as an answer oracle, and unlocks again after a win or loss. Commands are case-insensitive, bracketed button labels and aliases such as `play`, `try`, `clue` and `retry` canonicalise to the same commands, and invalid or extra-word input is refused with an explanation and no move spent. A state-aware `Buttons:` row under the panel shows only the controls that work right now — for example `Buttons: [Challenge] [Example] [Reset] [Help]` when idle and `Buttons: [Hint] [Restart] [Giveup] [Score] [Help]` while playing — and every label is also a typed command. Calculator-only snapshots keep the legacy `grow ...` form byte for byte and legacy snapshots still restore; challenge snapshots additionally record the seed and retry count (older challenge snapshots restore with seed 0), and restore rejects states that could not be reached in play.

## Platforms and manifest

Declared in `app.toml` (`id = "compound-growth"`, `name = "Compound Growth"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/compound-growth"`
- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/compound-growth-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, capabilities & tests:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` at `core/App.roc:34-35` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); `87` inline `expect` tests)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/compound-growth/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/compound-growth/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compound-growth/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compound-growth/stdio/build.sh
node pkgs/id/apps/compound-growth/test-web.mjs
```

## Host ABI & Platform Contracts

- **Core entrypoint & purity:** [`core/App.roc`](core/App.roc) exports `App.program` (`core/App.roc:20`) and `App.stdio_program` (`core/App.roc:27`) with `wants = |_model| "{}"` (`core/App.roc:34-35`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`, 87 inline `expect` checks).
- **Host adapters:** `program/main.roc` ([`roc-world`](../../examples/roc-world/ABI.md)) and `web/main.roc` ([`roc-web-wasm`](../../examples/roc-web-wasm/ABI.md), bundle `web/compound-growth-web.wasm`) bind `App.program`; `stdio/main.roc` ([`roc-stdio`](../../examples/roc-stdio/README.md), driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) binds `App.stdio_program`.
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/compound-growth"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `semantic` surface (`line_mode = true`).
- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) (`purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:35` and 87 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), platform entrypoints, and build scripts (audited `2026-12-31T23:02:25Z`; zero drift):

| `app.toml` key                     | Declared value                                                                                            | Verified source / script evidence                                                                                                                                | Status |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                         | `"compound-growth"`                                                                                       | `app_id = "compound-growth"` in [`core/App.roc`](core/App.roc) (`L144`)                                                                                          | Match  |
| `[app].name`, `version`            | `"Compound Growth"`, `"0.1.0"`                                                                            | Title and manifest metadata match [`app.toml`](app.toml)                                                                                                         | Match  |
| `[app].primary_genre`, `genres`    | `"calculator"`, `["calculator", "everyday-tool"]`                                                         | Calculator + challenge tool in [`core/App.roc`](core/App.roc) (`87` inline `expect` checks)                                                                      | Match  |
| `[program]`                        | `kind = "roc-world"`, `source = "program/"`                                                               | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:20`)                                                                           | Match  |
| `[interfaces.web]`                 | `mode = "adapter"`, `route = "/compound-growth"`                                                          | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program`                                                                                                       | Match  |
| `[platforms].supported`            | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), and [`stdio/main.roc`](stdio/main.roc) (`L10`, `App.stdio_program` at `core/App.roc:27`) | Match  |
| `[platforms]` surface & bundle     | `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/compound-growth-web.wasm"`        | [`web/build.sh`](web/build.sh) (`L16`, `--output=compound-growth-web.wasm`)                                                                                      | Match  |
| `[platforms]` purity & permissions | `purity = "pure"`, `permissions = []`                                                                     | `wants` returns `"{}"` at [`core/App.roc`](core/App.roc) (`L34-35`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))                           | Match  |
