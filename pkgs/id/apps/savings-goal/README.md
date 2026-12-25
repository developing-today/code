# Savings Goal

Plan equal weekly deposits to reach a target. For a $500 goal with $125 already saved and eight weeks left, save $46.88 per week for four weeks and then $46.87 per week for four weeks. Extra cents go into the earliest deposits.

Open [Everyday apps](https://id-launchpad.developing-today.workers.dev/try/#savings-goal) or enter `plan 500 125 8` on the line-based host. The `example` and `reset` commands work across hosts.

Enter a positive target of up to $999999.99, existing savings between $0 and $999999.99, and 1 to 5200 whole weeks. This calculation assumes no interest or fees. It makes no transfers or network requests.

## Challenge mode

Type `challenge` (aliases: `play`, `start`, `game`) to play a savings race against the clock. Level 1 asks for $600.00 in 6 months, saving at most $150.00 a month; each `save <amount>` (aliases: `deposit`, `put`, `pay`) is one month earning 1% interest, and every third month an expense shock ($30.00 on level 1) hits your balance. Reach the target by the deadline to win — bonus points for months to spare — or miss it and your score is halved. You start each level with 500 points and earn points for saving; the live score (including banked points) is always in the view, alongside danger and last-chance warnings when the goal gets tight.

- `hint` (alias: `clue`) suggests a monthly amount and costs 50 points
- `undo` takes back your last month (outside a challenge it remains workspace undo)
- `next` (aliases: `continue`, `advance`) after a win banks your score and starts a harder level: bigger target, tighter deadline, higher cap and shock
- `restart` (alias: `retry`) retries the current level, keeping banked points
- `status` repeats the current challenge state

Illegal moves — saving over the monthly cap, a non-positive or unparseable amount, `next` before a win — are rejected with feedback and do not consume a month. The view declares a `[Challenge] [Hint] [Undo] [Next] [Reset] [Help]` button row for hosts with a controls deck; keyboard/text input works as before, and the calculator and workspace commands are unchanged during a challenge. Challenge state snapshots use an `sg1` header wrapping the usual snapshot; plain legacy snapshots still restore exactly as before.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `plan 500.00 125.00 8`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.

## Manifest metadata

`app.toml` declares `id = "savings-goal"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/savings-goal` (`mode = "adapter"`), and all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, `wasm_bundle = "web/savings-goal-web.wasm"`, and 25 inline `expect` checks in `core/App.roc`.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/savings-goal/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/savings-goal/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/savings-goal/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/savings-goal/stdio/build.sh
```
