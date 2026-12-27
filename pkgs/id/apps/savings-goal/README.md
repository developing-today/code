# Savings Goal

Plan equal weekly deposits to reach a target. For a $500 goal with $125 already saved and eight weeks left, save $46.88 per week for four weeks and then $46.87 per week for four weeks. Extra cents go into the earliest deposits.

Open [Everyday apps](https://id-launchpad.developing-today.workers.dev/try/#savings-goal) or enter `plan 500 125 8` on the line-based host. The `example` and `reset` commands work across hosts; `reset` is a deliberate full reset of the calculator, workspace, and challenge.

Enter a positive target of up to $999999.99, existing savings between $0 and $999999.99, and 1 to 5200 whole weeks. This calculation assumes no interest or fees. It makes no transfers or network requests.

## Challenge mode

Type `challenge` (aliases: `play`, `start`, `game`) to play a savings race against the clock. Level 1 asks for $600.00 in 6 months, saving at most $150.00 a month; each `save <amount>` (aliases: `deposit`, `put`, `pay`) is one month earning 1% interest, and every third month an expense shock ($30.00 on level 1) hits your balance before the month is judged — including the deadline month. Reach the target by the deadline to win, with bonus points for months to spare and a grade (S/A/B/C by spare months and hints used), or miss it for grade F and a halved score. You start a fresh level with 500 points and earn points for saving; the live score (including banked points), the goal, and qualitative danger warnings are always in the view. `DANGER` means even saving the cap every remaining month cannot reach the goal; `LAST CHANCE` means one month is left. The exact winning amount is not shown for free — that is what a hint sells.

Levels escalate: the target grows by $100.00 per level while the monthly cap grows by only $21.00 (level 2: $700.00 in 5 months at up to $171.00/month; level 3: $800.00 at up to $192.00/month), the deadline is 5 months after level 1, and the shock grows to a $70.00 ceiling, so each level needs a larger share of the cap yet stays winnable.

- `hint` (alias: `clue`) costs exactly 50 points and names the smallest monthly amount that actually wins, allowing for interest and shocks. It is refused, not discounted, when your score is under 50; repeating it in the same state is free, and it is free when the goal is already doomed.
- `undo` takes back your last month while the challenge is live, without refunding hints bought after that month; a finished game is final, and otherwise `undo` remains workspace undo.
- `next` (aliases: `continue`, `advance`) after a win banks your score and starts the harder level.
- `restart` (alias: `retry`) retries the current level, keeping banked points and your current score (capped at 500, so a loss penalty sticks). It is refused after a win, where `next` is the way on.
- `challenge` during a game is refused rather than silently dropping banked points; `challenge new` abandons the game explicitly, keeping your calculator plan and workspace.
- `status` repeats the current challenge state, including grade after a win or loss.

Illegal moves — saving over the monthly cap, a non-positive or unparseable amount, extra words, glued words like `save150`, `next` before a win — are rejected with specific feedback and do not consume a month. The view declares only buttons that work in the current state, and each label is a command verbatim on text and terminal hosts alike: `[Challenge] [Example] [Help]` when idle, `[Save 150.00] [Hint] [Restart] [Help]` (plus `[Undo]` once a month can be taken back) while playing, `[Next] [Help]` after a win, and `[Restart] [Help]` after a loss. Capitalized button labels such as `Challenge`, `Save 150`, and `Help` work as typed commands too. The calculator and workspace commands are unchanged during a challenge. Challenge state snapshots use an `sg1` header wrapping the usual snapshot, with hint/undo bookkeeping appended additively; legacy `sg1` snapshots without those fields and plain legacy snapshots still restore, while unreachable states (for example a live game already at its deadline) are rejected with a message instead of restoring a broken game.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `plan 500.00 125.00 8`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.

## Manifest metadata

`app.toml` declares `id = "savings-goal"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/savings-goal` (`mode = "adapter"`), and all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, `wasm_bundle = "web/savings-goal-web.wasm"`, and 28 inline `expect` checks in `core/App.roc`.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/savings-goal/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/savings-goal/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/savings-goal/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/savings-goal/stdio/build.sh
```
