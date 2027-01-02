# Paycheck & Withholding Estimator

Estimate gross and net pay per cheque and per year from a salary, a per-cheque wage or an hourly rate, using flat withholding rates that you enter. `salary 80000 biweekly` then `withhold 22` reads "Gross: $3,076.92 a cheque, $80,000.00 a year" and "Net: $2,400.00 a cheque, $62,400.00 a year".

Commands work the same on every host:

- `salary 80000 biweekly` sets yearly pay, `wage 1000 weekly` sets gross pay per cheque, and `hourly 25 40 monthly` sets an hourly rate and hours a week, counted over 52 weeks. The period is optional and keeps the last one.
- `paid semimonthly` changes how often you are paid: weekly (52), biweekly or fortnightly (26), semimonthly or twice-monthly (24), monthly (12), quarterly (4) or annually (1).
- `withhold 22` sets a combined rate, and `withhold federal 12` or `withhold fica 7.65%` adds or replaces a named one. Up to 8 rates fit, and together they stay at or below 100 percent.
- `drop fica` removes a rate and `clear` removes them all.
- `example` loads the worked example, `reset` clears any finished challenge but keeps your pay setup (`reset all` clears the pay setup too; both keep challenge lineage — tier (with any pending win escalation or loss easing applied), attempt and hint debt — and both are locked while a challenge runs), and `help` lists the commands. Command names are case-insensitive; junk or wrong-arity input is a loud `ERROR:` and changes nothing.

All money is in whole cents. Each cheque rounds half up to the cent, and so does each rate's share of a cheque and of the year, so the app notes when the cheques add up to a little more or less than the yearly figure. Rates are the ones you enter: the app knows no tax tables, and its figures are an estimate, not tax advice. It makes no network requests.

## Platforms and manifest

Declared in `app.toml` (`id = "paycheck-estimator"`, `name = "Paycheck & Withholding Estimator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/paycheck-estimator"`):

- **Supported platforms (8):** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/paycheck-estimator-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & execution:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc:60` implements `wants = |_model| "{}"`)

## Build and test

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 91 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/paycheck-estimator/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/paycheck-estimator/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paycheck-estimator/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paycheck-estimator/stdio/build.sh
node pkgs/id/apps/paycheck-estimator/test-web.mjs
```

## Challenge mode

`challenge` (or `challenge <seed>`; the host seed seeds the first
game) starts a seeded 9-round arcade quiz: level 1 gross pay per
cheque from a salary and pay period, level 2 net pay after a
withholding percentage, level 3 yearly gross from an hourly wage.
Answer in whole dollars like `answer 1234` (an optional leading `$`
and commas between digits are accepted; decimals, words or extra
arguments are an `ERROR:` and cost no life). Correct answers pay
50 + 50 per level plus a streak bonus; the goal is 600 points with
3 lives, a wrong answer or `next` costs a life (so the high-value
level-3 rounds cannot be farmed by skipping), and the view shows
GOAL/DANGER/SCORE lines throughout and a GRADE (S-F; any loss or
forfeit is F, hints cap the grade) at the end. `hint` gives the
level's formula, at most 3 a game, each adding escalating debt
(25 + 5 per tier + 10 per hint already taken) against your effective
score; unpaid debt survives `quit`, `reset`, `example` and snapshot
restore and is settled only when a game finishes naturally (round 9
or out of lives). `quit` forfeits (grade F, same goal, debt carried);
winning and then typing `next` (or `challenge`) starts the next seed
at a raised goal (+150 per tier, capped at tier 5, with wider
question numbers from tier 2), a natural loss eases the goal one tier
for the retry, and `restart` retries the seed at the same (or eased)
goal. Every new game after the first salts the attempt, so answers
revealed by skipping, quitting or losing cannot be replayed through
`restart`, `next`, an explicit seed or `reset`; `guess` is an alias
for `answer`. While a challenge runs the estimator commands,
`example`, `reset`, `reset all`, `challenge` and `restart` are locked
and any pay setup entered beforehand is hidden, so the estimator
cannot leak the answer; the setup returns unchanged when the game
ends. The view declares a verbatim lowercase button row for the
default-controls deck, auto text box and Quake terminal —
`Buttons: [challenge] [example] [reset] [help]` when idle,
`Buttons: [next] [quit] [help]` during a challenge (with `[hint]`
prepended only when a hint can actually be bought or re-read), and
`Buttons: [next] [restart] [challenge] [example] [reset] [help]`
after it ends — and every label works exactly as typed. With no
challenge and no lineage the snapshot is exactly the legacy form; a
challenge (or idle lineage after reset) prefixes its numeric state
(`challenge-state …`, including tier and, when nonzero, attempt,
hints and debt) ahead of the same legacy text, legacy, pre-tier and
pre-lineage challenge snapshots restore unchanged, and only states
reachable in play validate (no forged instant wins, unearned scores,
unreachable streak/lives/hint combinations or unpaid debt after a
natural finish; `challenge-state` is not a typed command).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program` at `core/App.roc:9-19`) targeting the Wasm32 8-callback Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`, bundle `web/paycheck-estimator-web.wasm`) targeting the Web Wasm ABI v1 (`web_*`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program` at `core/App.roc:21-30`) targeting the native `x64musl` and `arm64musl` 3-callback stdio host (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md) and [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Capabilities (`wants`)**: [`core/App.roc`](core/App.roc) lines 59–60 implement `wants = |_model| "{}"` (no host subscriptions or requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).
- **Web & text-protocol routing**: `[interfaces.web]` declares `mode = "adapter"` at `route = "/paycheck-estimator"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `semantic` surface (`line_mode = true`).

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` apps are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).

## Manifest Drift Audit

Audited at base `58b2d057cf64432fa8e895a26e384307ca784051` (run `20270101-230000z`, model `Gemini`, `2027-01-01T23:00:00Z` / `2027-01-01T17:00:00-06:00`, seed `Gemini|2027-01-01T23:00:00Z|2027-01-01T17:00:00-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "paycheck-estimator"`, `name = "Paycheck & Withholding Estimator"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/paycheck-estimator"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/paycheck-estimator-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 60-60); **91** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
