# Savings Goal

Plan equal weekly deposits to reach a target. For a $500 goal with $125 already saved and eight weeks left, save $46.88 per week for four weeks and then $46.87 per week for four weeks. Extra cents go into the earliest deposits.

Open [Everyday apps](https://id-launchpad.developing-today.workers.dev/try/#savings-goal) or enter `plan 500 125 8` on the line-based host. The `example` and `reset` commands work across hosts; `reset` fully resets the calculator and workspace while no challenge is on the board (preserving the host seed, so it cannot re-deal the canonical board), and is refused while a challenge exists so it cannot refund hints, dodge a loss penalty, or drop banked points.

Enter a positive target of up to $999999.99, existing savings between $0 and $999999.99, and 1 to 5200 whole weeks. This calculation assumes no interest or fees. It makes no transfers or network requests.

## Challenge mode

Type `challenge` (aliases: `play`, `start`, `game`) to play a savings race against the clock. Level 1 asks for $600.00 in 6 months, saving at most $150.00 a month; each `save <amount>` (aliases: `deposit`, `put`, `pay`) is one month earning 1% interest, and every third month an expense shock ($30.00 on level 1) hits your balance before the month is judged — including the deadline month. Reach the target by the deadline to win, with bonus points for months to spare and a grade (S for winning a month early without hints on an uneased attempt — the fastest finish this ladder allows — then A/B/C/D by spare months and hints used), or miss it for grade E (at least 90% of the target) or F and a halved score; a loss retry is eased by one extra month (grade capped at A, easing never stacks). You start a fresh level with 500 points and earn points for saving; the live score (including banked points), the goal, and qualitative danger warnings are always in the view. `DANGER` means even saving the cap every remaining month cannot reach the goal; `LAST CHANCE` means one month is left. The exact winning amount is not shown for free — that is what a hint sells.

Levels escalate: the target grows by $100.00 per level while the monthly cap grows by only $21.00 (level 2: $700.00 in 5 months at up to $171.00/month; level 3: $800.00 at up to $192.00/month), the deadline is 5 months after level 1, and the shock grows to a $70.00 ceiling, so each level needs a larger share of the cap yet stays winnable. The host seed varies each round: a nonzero seed rotates a small variant through target, cap, and shock together (seed 0 is the canonical ladder above), staying winnable because the cap shift outruns the target shift.

- `hint` (alias: `clue`) costs exactly 50 points, at most 3 per level, and names the smallest monthly amount that actually wins, allowing for interest and shocks. It is refused, not discounted, when your score is under 50 or the cap is reached; repeating it in the same state is free (already paid), and it is not sold at all when the goal is already doomed — the free `DANGER` warning says so without exact figures. The `hint` button is only declared when a hint would actually sell.
- `undo` takes back your last month while the challenge is live, without refunding hints bought after that month; with no month to take back it says so instead of falling through to the workspace. A finished game is final, and outside a live challenge `undo` remains workspace undo.
- `next` (aliases: `continue`, `advance`) after a win banks your score and starts the harder level.
- `restart` (alias: `retry`) retries the current level, keeping banked points. Restarting a live round after at least one month is a forfeit: your score is halved exactly as a loss would halve it (so a doomed round cannot dodge the penalty by restarting before the deadline), hints already bought carry into the retry (count, cap, and grade effect; no free repeat), and the carried score is capped at 500 minus 50 per carried hint. Restarting at month 0 is free; restarting after a loss keeps the already-halved score and eases the deadline by one month. It is refused after a win, where `next` is the way on.
- `challenge` during a game is refused rather than silently dropping banked points; `challenge new` abandons the game explicitly, keeping your calculator plan and workspace but dropping banked points and carrying your score under the same priced rules as `restart` (live abandonment after a month forfeits half the score, hints carry, cap 500 minus 50 per carried hint), so abandoning never refunds hints or launders a hinted win into a clean grade.
- `status` repeats the current challenge state, including grade after a win or loss.

Illegal moves — saving over the monthly cap, a non-positive or unparseable amount, extra words, glued words like `save150`, `SAVE150`, or `deposit150`, unknown or mixed-case verbs, `next` before a win, `reset` while a challenge exists — are rejected with specific feedback, change no game state, and do not consume a month. While a challenge is live the calculator and workspace are locked as an oracle: `plan`, `example`, presets, history, pin/compare, redo, and export are refused with an explanation, any earlier calculation is masked in the view, and the exact winning amount stays behind the paid hint; they unlock again when the round ends. The view declares only buttons that work in the current state, in a `Buttons:` row whose labels are the exact lowercase command tokens verbatim on text and terminal hosts alike: `Buttons: challenge | example | help` when idle, `Buttons: save 150.00 | hint | status | restart | help` (plus `undo` once a month can be taken back, minus `hint` when a hint would not sell) while playing, `Buttons: next | status | help` after a win, and `Buttons: restart | status | help` after a loss. Capitalized typed forms such as `Challenge`, `[Save 150.00]`, and `Help` are still accepted as aliases, as are canonicalised second words (`challenge NEW`, `preset SAVE trip`, `pin A`, `export CSV`), but they are never declared as button labels. Challenge state snapshots use an `sg1` header wrapping the usual snapshot, with hint/undo bookkeeping, then the seed, then the ease flag appended additively; legacy `sg1` snapshots without those fields restore with target, cap, and deadline normalised to the canonical ladder for their level and hints clamped to the cap, plain legacy snapshots still restore, and forged or unreachable states (invented score or banked points beyond what that month/status/hint count can reach, a target or deadline off the ladder for the seed and ease flag, an unreachable balance, a live game already at its deadline, out-of-range fields) are rejected with a message instead of restoring a broken game — all snapshot caps are computed from bounds-checked values, so forged fields cannot overflow the restore arithmetic.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `plan 500.00 125.00 8`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.

## Manifest metadata

`app.toml` declares `id = "savings-goal"`, `name = "Savings Goal"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/savings-goal` (`mode = "adapter"`), and all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` (`core/App.roc:36-37`; see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)), `wasm_bundle = "web/savings-goal-web.wasm"`, and 48 inline `expect` checks in `core/App.roc` (`core/App.roc:1150-1671`).

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/savings-goal/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/savings-goal/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/savings-goal/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/savings-goal/stdio/build.sh
```

## Host ABI & Platform Contracts

See [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) for the shared host ABI and capability-request contracts. All three standalone `build.sh` scripts reject arguments with exit `2`.

- **[`program/main.roc`](program/main.roc) (`roc-world`):** Binds [`roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = App.program` ([`core/App.roc`](core/App.roc) lines 12–22: `Panel.keep_status` over `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`). Built by standalone `program/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`) to `program/savings-goal.wasm`.
- **[`web/main.roc`](web/main.roc) (`roc-web-wasm`):** Binds [`roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = App.program`. Built by standalone `web/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`, and `wasm_size_budget`) to `web/savings-goal-web.wasm`, matching [`app.toml`](app.toml) `wasm_bundle`.
- **[`stdio/main.roc`](stdio/main.roc) (`roc-stdio`):** Binds [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) ([`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) with `program = App.stdio_program` ([`core/App.roc`](core/App.roc) lines 24–33). Built by standalone `stdio/build.sh` (`--target=x64musl`) to `stdio/savings-goal-stdio`.
- **Semantic-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "semantic"` and `line_mode = true`.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
