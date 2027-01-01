# Paint Plan

Open [Paint Plan](https://id-launchpad.developing-today.workers.dev/try/#paint-plan) or enter `paint 420 2 350 10` in a line-based host. Covering 420 square feet twice with 10% extra takes 924 square feet of coverage. At 350 square feet per can, buy 3 cans, with 126 square feet of coverage left.

Use matching units for total surface area and coverage per can, such as square feet or square meters. Use the coverage rate on your paint label. Enter each area from `0.01` to `999999.99` with at most two decimal places, `1` to `10` whole coats, and an extra allowance from `0` to `100` in whole percentage points. Inputs are single-line and limited to 160 UTF-8 bytes (multiline input is rejected).

The app multiplies before rounding up to whole cans. Even a fractional excess beyond an exact multiple of the can size counts. Coverage displayed can have up to four decimal places. Unused coverage is measured after the extra allowance.

## Commands and snapshots

- `paint <area> <coats> <coverage> <extra_pct>` — compute cans to buy, total area with extra, and remaining coverage.
- `example` — load `paint 420 2 350 10` (paused mid-job, like the calculator).
- `reset` — clear the calculation, workspace, and any campaign. `reset` must be typed on its own; `reset now` clears nothing. Resetting mid-campaign does not erase unpaid hint cost (it becomes hint debt, below) and deals a new job set next campaign.
- `help` — display usage and workspace command help.

Command words may be capitalized or upper-case (`Play`, `ANSWER 3`, `Paint ...`, `preset SAVE Bath` — preset names keep their case). Extra words never act: `quit now`, `+ now`, `score now`, and similar are rejected with a loud `ERROR:` explanation and change nothing beyond the message, and unknown commands are named rather than silently ignored.

`snapshot` saves the most recent valid calculation in normalized form (`paint <area> <coats> <coverage> <extra>`, with area and coverage formatted to two decimal places); while idle it is byte-identical to the legacy form. `restore` replays snapshot strings starting with `paint ` and falls back to the initial empty state otherwise (workspace presets, history, and pins are not encoded in `snapshot`). Rejected inputs hide calculation output lines while keeping the last valid saved fields intact. While a challenge campaign is running or finished, `snapshot` appends a `game ...` suffix carrying the campaign and one-step undo state; legacy snapshots without it restore exactly as before, and workspace presets, pins, and history keep storing the plain `paint ...` command only. Two further additive suffixes, `seed <0-3>` (job-set variant) and `debt <0-90>` (hint debt), are each omitted at their default, so seed-0/no-debt snapshots stay byte-identical to the legacy form. A restored campaign segment must describe a reachable state — level, lives, tries, hints, streak, status, and a score no higher than the maximum awards for the jobs already cleared — so forged segments (impossible score, level, lives, or a win that was never played) restore no campaign, and an out-of-bounds `seed`/`debt` suffix restores nothing. Typing a snapshot segment as a command is rejected and changes nothing.

## Challenge game

`play` starts an 8-job arcade campaign: each job gives an area, coats, coverage per can, and extra percent, and you must buy the exact number of cans (`area × coats × (1 + extra%) / coverage`, rounded up) — too low leaves bare patches, too high wastes cans. Jobs escalate from 120 sq units in 1 coat to 3600 sq units in 3 coats. The Buttons row is state-aware — idle `Buttons: [play] [example] [help] [reset]`, playing `Buttons: [+] [answer] [hint] [quit] [help]` (`[-]` once the pick is above 1, `[undo]` only after a pick change, `[hint]` only while hints remain), finished `Buttons: [next] [quit] [reset] [help]` — and the Panel actions mirror it; bracket text is exactly a live command, the same ones the text box and terminal drive. The seed deals one of four job-set variants (seed 0 is the legacy set; other variants scale job areas), and finishing, quitting or resetting a campaign advances the variant, so the next campaign is never the set just played or farmed.

- `answer <n>`, a bare number, `enter <n>` / `go <n>`, or `+` / `-` to set a pick then `answer` — commit an exact can count (1–999). Invalid answers are explained and spend no try.
- Jobs 1–6 allow 3 tries, jobs 7–8 only 2; the campaign has 3 lives. A miss costs 10 points (never below 0, and the message says what was actually deducted) and says too low or too high. Running out of tries costs a life and retries the job without revealing the exact answer; `DANGER` warnings flag the last try, the last life, or both.
- Clearing a job awards `50 + 25×level + 25×unused tries + 10×streak − 15×hints` points; a perfect campaign scores 1930. Grades: S at 1750, A at 1450, B at 1050, C at 700, D at 400, F below 400, shown on both wins and losses. `hint` gives up to 3 staged hints per job (setup, total with extra, division); each hint's 15-point cost applies even at score 0, stays spent if you lose a life and retry, and any hint cost left unpaid by quitting, resetting or losing becomes hint debt (capped at 90) that survives those exits and is repaid from later awards. `undo` only takes back a pick change (`+` / `-`) — it never refunds a hint, a try, a life, or a result, and cannot resurrect a win or loss. `score` reports progress.
- After a win, `next` starts a harder replay — a new job set with one fewer life (down to 1, then a 2-try first job) and the score reset to 0. After a loss, `next` retries a new job set at score 0 with 3 lives — nothing is banked, but hint debt carries. `quit` leaves the campaign, reports the outcome and grade, keeps your calculation and workspace, converts unpaid hints to debt, and deals a new job set next time.
- The calculator, `example`, and workspace commands are paused mid-job (answer, hint, undo, or quit first), so none of them can act as an exact-answer oracle. After a win or loss, a successful calculator or workspace command — or `example` / `reset` — clears the campaign, but a failed one (a typo, a missing preset, a malformed `paint`) preserves the result. While idle, the view and records are exactly the calculator's.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

## Platforms and manifest

Declared in `app.toml` (`id = "paint-plan"`, `name = "Paint Plan"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `topics = ["home-diy"]`, `tags = ["painting", "renovation", "coverage"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/paint-plan"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/paint-plan-web.wasm"`
- **Purity, permissions & tests:** `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"` with no network requests and defines 37 inline `expect` checks)

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `App.program`; `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) exposes `App.stdio_program`.
- **Capability declarations:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc:36-37` (`wants = |_model| "{}"`).
- **Build scripts & outputs:** `program/build.sh` (`program/paint-plan.wasm`), `web/build.sh` (`web/paint-plan-web.wasm`, checked via `wasm_size_budget paint-plan paint-plan-web.wasm`), and `stdio/build.sh` (`stdio/paint-plan-stdio`) enforce a zero-argument interface and exit with status `2` on unexpected arguments.

## Checks

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/paint-plan/core/main.roc  # 37 inline expect checks in core/App.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/paint-plan && bash program/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/paint-plan && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/paint-plan && bash stdio/build.sh'
```

## Manifest Drift Audit

Audited at base `bbea001f59a626d1c80e8aeb1e63fdb17d5720d5` (run `20270101-185857z`, model `Gemini`, `2027-01-01T18:58:57Z` / `2027-01-01T12:58:57-06:00`, seed `Gemini|2027-01-01T18:58:57Z|2027-01-01T12:58:57-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "paint-plan"`, `name = "Paint Plan"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Topics:** `home-diy`
- **Tags:** `painting, renovation, coverage`
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/paint-plan"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/paint-plan-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 37-37); **37** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
