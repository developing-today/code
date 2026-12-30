# Lumber Board-Foot

Work out board feet and cost for lumber, and how many deck boards cover a width. Board feet are thickness × width (nominal inches) × length (feet) / 12. Deck boards run along the deck's length, spaced by board width plus gap across its width; the calculator reports the board count, total decking length, and whether the last board trims or leaves an edge gap. On top of the calculator sits an 8-job arcade campaign over the same math.

## Host & Manifest Contract

From [`app.toml`](./app.toml):

- **Identity:** `id = "lumber-boardfoot"`, `name = "Lumber Board-Foot"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/lumber-boardfoot"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/lumber-boardfoot-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (no network or filesystem access; matches `wants = |_model| "{}"` in [`core/App.roc`](./core/App.roc) lines 33–34, covered by 47 inline `expect` tests at lines 911–1134)
- **Build & test:** From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lumber-boardfoot/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/lumber-boardfoot/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/lumber-boardfoot/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/lumber-boardfoot/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/lumber-boardfoot/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/lumber-boardfoot/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lumber-boardfoot/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lumber-boardfoot/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lumber-boardfoot/stdio/build.sh
node pkgs/id/apps/lumber-boardfoot/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app lumber-boardfoot
```

([`program/build.sh`](./program/build.sh) emits `program/lumber-boardfoot.wasm`, [`web/build.sh`](./web/build.sh) emits `web/lumber-boardfoot-web.wasm`, [`stdio/build.sh`](./stdio/build.sh) emits `stdio/lumber-boardfoot-stdio`, and [`test-web.mjs`](./test-web.mjs) exercises the web bundle.)

## Host ABI & Platform Contracts

- **Shared Roc core ([`core/App.roc`](./core/App.roc))**: Defines `State : Model` (line 7), exports `program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })` (lines 9–19) and `stdio_program = { init, update, view: stdio_view }` (lines 21–30), implements `wants = |_model| "{}"` (lines 33–34), and includes 47 inline `expect` tests (lines 911–1134).
- **World host adapter ([`program/main.roc`](./program/main.roc))**: Binds `program = App.program` against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) under [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md). [`program/build.sh`](./program/build.sh) is a zero-argument standalone `wasm32` build (`--wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` and `validate`) emitting `program/lumber-boardfoot.wasm`.
- **Web WASM adapter ([`web/main.roc`](./web/main.roc))**: Binds `program = App.program` against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) under [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md). [`web/build.sh`](./web/build.sh) is a zero-argument standalone `wasm32` pipeline (`wasm-opt`, `wasm-tools`, plus `wasm_size_budget lumber-boardfoot lumber-boardfoot-web.wasm` via [`../../examples/wasm-size-budget.sh`](../../examples/wasm-size-budget.sh)) emitting `web/lumber-boardfoot-web.wasm`.
- **Stdio adapter ([`stdio/main.roc`](./stdio/main.roc))**: Binds `program = App.stdio_program` against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig); see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)); [`stdio/build.sh`](./stdio/build.sh) is a zero-argument standalone `x64musl` native build emitting `stdio/lumber-boardfoot-stdio`.
- **Capabilities & wants ([`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))**: `wants` returns `"{}"` with no capability requests, matching `purity = "pure"` and `permissions = []` in [`app.toml`](./app.toml) (`app.toml:22-23`) per [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

## Commands & Input Limits

Commands are single-line inputs up to **160 UTF-8 bytes** and are **case-insensitive** (canonicalized to lowercase before dispatch, so the deck, text box and terminal drive the same commands). Junk — multi-line or oversized input, unknown/empty commands, extra words after a stand-alone verb, out-of-range arguments, or a command that is invalid in the current state — answers `ERROR: …` with **zero state change**: the snapshot, calculator result, and every campaign field are preserved; only the message and `ok` flag change.

- `board <thickness> <width> <length> [count] [price]` — board feet per board, optional total for `count` boards, optional total cost at `price` per board foot. Pass plain decimals for `price` (no leading `$` or commas).
- `deck <length> <width> <board_width_mm> <gap_mm>` — board count, total linear metres of decking, and edge fit for a deck.
- `example` — runs a calculator example whose numbers match no challenge job; paused mid-job like the calculator, so it can neither clear nor answer a running job.
- `reset` — clears the calculator and any campaign, but never the ledger (see below): mid-job it forfeits like `quit`; after a win/loss it applies the tier step; while idle it preserves tier, salt and debt.
- `help` — displays usage guidance while keeping the current state. `score` reports `SCORE:`/`GRADE:`/tier/salt/debt standing.
- Challenge commands (`play`, `answer`, `hint`, `undo`, `next`, `quit`, `+`/`-`) are described under [Challenge Campaign](#challenge-campaign) below.

## Ranges, Formulas & Rounding

- **Board inputs:** thickness `0.01`–`24` inches (up to 2 decimals), width `0.01`–`48` inches (up to 2 decimals), length `0.01`–`100` feet (up to 2 decimals), whole-number count `1`–`10000` (defaults to `1`), and price `0.01`–`1000` per board foot (up to 2 decimals).
- **Board arithmetic:** All arithmetic uses integers (`U64`). Per-board feet round `thickness × width × length / 12` half up to the hundredth; total board feet round `thickness × width × length × count / 12` half up to the hundredth from the unrounded product; total cost multiplies that rounded total by `price` and rounds half up to the cent.
- **Deck inputs:** length and width `0.01`–`999.99` metres (up to 2 decimals), whole-millimetre board width `1`–`1000` mm, and whole-millimetre gap `0`–`100` mm.
- **Deck layout & edge outcomes:** Boards run along the deck's length. With `span = width_m × 1000` mm, the board count is `ceil(span / (board_width_mm + gap_mm))` and the actual coverage across the width is `covered = boards × board_width_mm + (boards - 1) × gap_mm`. Depending on `covered` vs `span`, the final line reports an exact fit, a trim off the last board (`covered > span`), or a remaining gap at the edge (`covered < span`).

## Challenge Campaign

An 8-job arcade campaign. Every job wants one exact whole-number answer — too low falls short, too high overshoots. Job kinds escalate: single-board board feet, a multi-board total, a priced order, deck board counts, total decking length, and a larger priced order. The seed picks the starting **tier** (0–3; bigger dimensions and awards at higher tiers); each attempt's **salt** re-deals every job's size on top of the tier, so a memorized or pre-calculated run does not replay. The view always carries a `GOAL:` line, a `SCORE:`/`GRADE:` line with tier/salt/debt, and a `DANGER:` line (last try, last life, both, or none).

- **Commands:** `play` (aliases `start`, `begin`, `again`) starts a campaign; `next` restarts after a win or loss. `answer <n>` commits an answer, a bare number does the same mid-job, and `+`/`-` (aliases `up`/`down`, `right`/`left`, `more`/`less`, `w`/`s`, `d`/`a`) adjust a pick by 1 while `++`/`--` adjust by 10 (clamped to 1–999), which plain `answer` (aliases `guess`, `submit`, `enter`, `go` — all keeping an optional `<n>`) commits. `hint` (alias `clue`) gives up to 3 staged hints per job (the latest stays on screen), `undo` takes back **only a pick change** — answers, hints and finished campaigns stand, so it cannot refund a miss/hint or resurrect a loss — and `quit` (alias `stop`) leaves the campaign. The declared button row is state-aware and verbatim lowercase — idle `Buttons: [play] [example] [help] [score] [reset]`, playing `Buttons: [answer] [+] [-] [++] [--] [hint] [undo] [help] [score] [quit] [reset]` (with `[hint]`/`[undo]` dropping out when they would only error), finished `Buttons: [next] [quit] [example] [help] [score] [reset]` — every label works typed exactly in the deck, text box and terminal, and Panel actions (example, play, answer, +, -, ++, --, hint, undo, next, quit, help, score, plus the kit's reset) drive the same commands.
- **Scoring and debt:** clearing a job awards `50 + 25×level + 10×tier + 25×unused tries + 10×streak − 15×hints used` (jobs and awards escalate each round and with tier; a flawless tier-0 run scores 1980). Each hint is priced against the award even at score 0 and stays spent if a life is lost. **Debt** (cap 600) is paid out of later awards — each clear still keeps at least 10 points — and no exit erases it: quitting or resetting mid-job forfeits `25 + 25×job reached` plus any unpaid hints into debt, losing a campaign converts its unpaid final hints into debt, and debt survives quit, reset and snapshot restore until repaid. A miss costs 10 points (floored at 0) and one of 3 tries per job; running out of tries costs one of 3 lives and retries the job **without revealing the exact answer**; running out of lives ends the campaign. Clearing all 8 jobs wins. Grades: S ≥1800, A ≥1500, B ≥1100, C ≥700, else D.
- **Tier and salt:** every exit from a campaign (next/play, quit, reset, or clearing a finished campaign with the calculator/`example`) increments the attempt salt, which re-deals job sizes. A **win escalates** the tier (cap 3), a **loss eases** it (floor 0), and quit/reset mid-job keep the tier — so there is no easing or re-dealing without paying the forfeit or finishing the campaign.
- **Calculator interplay:** the calculator and `example` are paused mid-job (`board`/`deck` fail with `ERROR:` until you answer, hint, undo, or quit), so neither can act as an answer oracle. Using the calculator (or `example`) after a win or loss clears the campaign, applies the tier step and salt re-deal, and says so with the final `SCORE:`/`GRADE:`; while idle, view and records show the calculator rows exactly as before, with game rows appearing only during/after a campaign.

## Persistence

- `snapshot` emits the last accepted calculator command (or `""` before any calculation). During/after a campaign it appends one `game …` suffix record (level, score, lives, tries, pick, hints, streak, status, plus the one-step undo state), so host saves restore the whole game. Legacy snapshots are byte-identical: the seeded set appends only the old `variant <n>` record (0–3), and any other ledger state appends one additive `meta <tier> <salt> <debt>` record.
- `restore` replays only calculator-prefixed strings (case-insensitively, plus valid `game …`/`variant <n>`/`meta …` suffixes when present), falling back instead of trusting tampered lines. Beyond the kit's field ranges, only reachable campaign states restore: a playing score cannot exceed the flawless prefix before its job at its tier (while debt is owed, at most 10 points were kept per cleared job, and the debt is capped by 600 minus the minimum payments those clears must have made), a win has no debt left, its pick is the dealt final answer, and its score is bounded by tries/hints/streak/tier, a loss has neither lives nor tries, has paid at least nine miss penalties from that prefix, and its debt includes the unpaid final hints, and a saved undo slot was taken mid-job under the same cap. Ledger records are bounded (tier 0–3, salt 0–999, debt 0–600), and salt 0 is the first deal (tier is the seeded variant, debt 0 except on a loss). A flawless-looking win is the bound: it is a reachable state, so it cannot be told from a genuine save. Legacy snapshots without the new record, and legitimately reached campaign states, restore unchanged.

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` apps are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
