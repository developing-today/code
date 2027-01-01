# Mortgage Refinance

Compare your mortgage payment now with the payment after refinancing, and see the month in which the lower payment wins back the closing costs. A $300,000 balance at 7% over 30 years costs $1,995.91 a month. Refinanced to 6% over 30 years it costs $1,798.65, which is $197.26 less, so $6,000 of closing costs are covered in month 31.

Enter `refi 300000 7 6 6000`: the balance, the current yearly rate, the new yearly rate and the closing costs. Add the years left on the current loan and the new loan's term, like `refi 300000 7 6 6000 25 30`. The years left default to 30, and the new term defaults to the years left. Amounts may have a leading `$` and thousands commas. The `example`, `help` and `reset` commands work across hosts.

| Result line    | What it means                                                                              |
| -------------- | ------------------------------------------------------------------------------------------ |
| Now / After    | The level monthly payment of principal and interest for each loan.                         |
| Saves or Costs | The difference between the two payments.                                                   |
| Breaks even    | The first month in which the monthly savings added up cover the closing costs.             |
| All payments   | Every monthly payment added up for each loan, with the closing costs added to the new one. |

Balances run from $1 to $10,000,000, closing costs from $0 to $1,000,000, rates from 0% to 25% with up to 3 decimals, and terms from 1 to 50 whole years. Both loans are fixed-rate with monthly payments; property taxes, insurance and mortgage insurance are left out, and the new loan's balance does not include costs rolled into it. A longer new term can lower the payment and still cost more in total, which the last line shows.

## Challenge mode

Type `challenge` to play for points over 10 levels. The `Buttons: [cmd]` row is state-aware: it lists only the exact lowercase commands that work right now (for example `Buttons: [pick 1] [pick 2] [pick 3] [keep] [hint] [reset] [challenge] [quit] [help]` at the start of a level — `[undo]` appears only once an undo would actually succeed — and `[next]` only after a level ends), and the same commands drive the default controls, the text box and the terminal. Commands are case-insensitive, button labels typed with their brackets work too, and aliases like `play`, `choose`, `clue`, `continue`, bare `1`–`4`/`a`–`d` and `pick a`–`pick d` are accepted. Invalid input explains itself, says nothing was consumed, and costs no move, points, hint or undo.

Each level shows a loan, three refinance offers and keeping the current loan; pick one before your moves run out. The GOAL line states the savings target and horizon, judged on total cost over that horizon — every payment, the closing costs, and the balance still owed at the end — not on the monthly payment alone, and a DANGER line warns when one trap leaves you on your last chance. The host seed rotates the offers, shifts which levels favour keeping, and jitters closing costs upward in $250 steps between runs (seed 0 is the classic run). You start with 100 points; a wrong pick costs 25 points (or whatever you have left, stated honestly) and a move. `hint` costs 15 points, is capped at once per level, names the best move, and is refused if you cannot cover it or have already used it. Clearing a level banks an award that grows with the level, moves to spare, and how far past the target you land, with every grade reachable from S (flawless: no hint, first pick, no debt) through A/B/C/D/E to F for a game over; clearing level 10 completes the campaign, so there is no endless score farming. `next` moves to a harder level (bigger balance and target, shorter horizon, fewer moves) or retries after a game over for half award. Because the information stays with you, undoing a pick, hint, `next` or `challenge` and resetting a level each cost a 15-point info fee, and information debt — 15 per hint, wrong pick or abandoned level, capped at 45, shown in the HUD — survives reset, quit, loss, undo and a fresh `challenge`, where it is deducted from the fresh 100; only clearing a level wipes it, and it caps the grade at B. `undo` takes back the last successful command, `reset` restarts the current level from its starting stake minus 15, preserving level, retries, seed and debt, `challenge` starts a fresh run, and `quit` leaves the challenge for the calculator (quitting cannot be undone). The calculator and `example` pause during a level and after a loss so they cannot be used as an oracle; they work again after clearing a level and after quitting. Game snapshots are versioned command history (`v2;challenge;pick 1`, or `v3;seed 1;challenge;pick 3` for a seeded run, debt re-derived by replay so no new field is stored); older calculator snapshots like `refi 300000 7 6 6000` still restore as before, and forged snapshots are size-capped, must match that exact structure with commands already in canonical form, have their seed clamped, and replay in linear time through the same validation as live play.

Payments use the standard formula balance × r / (1 − (1 + r)^−n) with r the yearly rate over 12. The factor is built month by month in Roc `Dec` (18 decimal places) and the payment is rounded half up to the cent once. The totals multiply that rounded payment by the number of months, so they can differ by a few cents from a lender's schedule, which adjusts the final payment. It makes no network requests.

## Platforms and build

Declared in `app.toml` (`id = "mortgage-refinance"`, `name = "Mortgage Refinance"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/mortgage-refinance"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/mortgage-refinance-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:31-32` defines `wants = |_model| "{}"` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))
- **Tests:** 136 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capabilities (`core/App.roc:31-32`)**: returns `"{}"` (no host subscriptions or capability requests per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching `purity = "pure"` and `permissions = []` in `app.toml`.

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (1,415 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`), and [`test-web.mjs`](test-web.mjs) at base commit `f7eee7505c93` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "mortgage-refinance"`, `name = "Mortgage Refinance"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/mortgage-refinance"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/mortgage-refinance-web.wasm"` matches `web/build.sh`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_model| "{}"` (`core/App.roc:31-32`), with `App.program` (`17`), `App.stdio_program` (`24`), `layout` (`127-128`), `records` (`133-134`), `title = "Mortgage Refinance"` / `app_id = "mortgage-refinance"` (`179-180`), `snapshot` (`1101`), `restore` (`1129`), and `136` inline `expect` checks (`1204-1415`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app mortgage-refinance` alongside `roc test core/main.roc` and `node test-web.mjs`.
