# Sale Price

[Open Sale Price](https://id-launchpad.developing-today.workers.dev/try/#sale-price) to estimate a checkout total. Enter an original price, the percentage off, and the applicable sales tax percentage. You can use zero for either rate.

On a line-based host, try `sale 60 10 5`. A 10% discount saves $6.00 on a $60.00 item. A 5% tax adds $2.70 to the discounted price, bringing the total to $56.70.

Use a dollar price from 0 to 999999.99 and percentages from 0 to 100, each with up to two decimal places. The app rounds the discount and tax separately to cents, with half cents rounded up. Local tax and store rules may differ.

Use `example` to try the sample or `reset` to clear the calculation (reset keeps any challenge campaign, score, and workspace setup). A saved copy stores the last valid inputs and recomputes the result on open. All calculations are local.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Platforms and build

Declared in `app.toml` (`id = "sale-price"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/sale-price"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/sale-price-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Build & test:** From `pkgs/id/apps/sale-price/` inside `nix develop ./pkgs/id`:

```sh
roc check core/App.roc
roc check core/main.roc
roc test core/main.roc  # 49 inline expect checks in core/App.roc
bash program/build.sh   # outputs program/sale-price.wasm
bash web/build.sh       # outputs web/sale-price-web.wasm
bash stdio/build.sh     # outputs stdio/sale-price-stdio
node test-web.mjs
```

## Arcade challenge

An arcade-quarter challenge mode sits alongside the calculator; with no challenge active the calculator, workspace, and saved snapshot format are exactly as before. The view (deck layout and line-based/stdio view alike) declares a goal line (clear all 5 challenge rounds by entering each exact total) and a state-aware `Buttons:` row whose tokens work typed verbatim: `challenge | sale <price> <discount%> <tax%> | example | help | reset` when inactive, `answer <total> | hint | quit | help | reset` during a round, and `next | challenge | sale <price> <discount%> <tax%> | example | help | reset` after a win, loss, or quit.

- `challenge` starts round 1 with 3 lives and score 0. Each round prompts with a price, discount, and tax, and the seed shifts every round so campaigns differ. `challenge` during a round is refused, so lives, score, and hints cannot be reset mid-round; from a terminal state it restarts at set 1 with score 0 and advances the seed, so the memorised board does not replay verbatim.
- `answer <total>` checks the exact total (same round-each-line-to-cents rule as the calculator). A correct answer scores +100 plus a round bonus (+10 per round past the first) and a streak bonus (+10 per consecutive correct answer), then advances. A wrong answer loses a life and says whether it was too high or too low, with a `DANGER: 1 life left!` warning at one life. Malformed, mistimed, extra-word, unknown, and malformed workspace inputs (e.g. `undo extra`, `export bogus`) are `ERROR` status with zero game-state change and never cost a life.
- The calculator and workspace are locked during a round — `sale`, `example`, presets, history, undo/redo, and exports are refused with feedback — so they cannot act as an oracle for the exact total, and a calculation set up before starting is never shown mid-round. Undo, redo, and preset load also stay locked while a campaign is active so score, lives, and hints cannot be rewound. The example is not any challenge round.
- `hint` reveals the sale-price subtotal (before tax), at most 2 per set, for -25 points: paid from points earned this set first, with any remainder carried as debt that future gains repay, so a hint is never free at score 0 and retrying after a loss or quit does not refund it.
- Clearing all five rounds shows the win banner with a grade (S only for a flawless, hint-free win; then A/B/C at reachable earned-point bands 660/630/below). Losing all 3 lives shows the lose banner with a D/F grade, and `quit` ends a set early with its honest score and grade. `next` after a win starts a harder set — price, discount, and tax keep lifting (rates clamp, price keeps rising) — with the score banked; `next` after a loss or quit retries the same set with the banked score and hint debt kept. Banked score never decreases within a campaign.
- Challenge commands never touch the workspace history. Snapshots are unchanged when no challenge is active (`sale 60.00 10.00 5.00` for the example); an active challenge appends its state (`... challenge <set> <round> <score> <lives> <phase> <streak> <banked> <hints> <debt> <seed>`, or that suffix alone when no calculation exists). The earlier suffix without `<hints> <debt> <seed>` still restores with those defaulted to 0, and snapshots no reachable play can produce (impossible score — including in the legacy format — streak, lives, or phase/round combinations, or oversized forged fields) are rejected, with bounds checked before any arithmetic on snapshot values. Records include the challenge round and score while a challenge is active.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:35-36`)**: returns `wants = |_model| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
  matching [`app.toml`](app.toml) (lines 22–23: `purity = "pure"`, `permissions = []`, 49 inline `expect` checks).

## Manifest & Platforms

- **Manifest (`app.toml`):** `id = "sale-price"`, `name = "Sale Price"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Program:** `[program]` `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/sale-price"`, `wasm_bundle = "web/sale-price-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
- **Purity & permissions:** `purity = "pure"`, `permissions = []`; verified against `core/App.roc:35-36` (`wants = |_model| "{}"`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Verification commands (from repo root):**
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/sale-price/core/App.roc`
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/sale-price/core/main.roc`
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/sale-price/core/main.roc` (49 inline `expect` checks in `core/App.roc`)
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/sale-price/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/sale-price/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/sale-price/stdio/build.sh`
  - `node pkgs/id/apps/sale-price/test-web.mjs`

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `sale-price` Roc Plaza calculator app (`pkgs/id/apps/sale-price`, manifest tracked by [`roc_app_census.py`](../../scripts/roc_app_census.py)) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (patch-series handoff follows the [Patch-Series Exchange Contract (`r3`)](../../../../doc/living/patch-series-exchange.md#the-published-folder-layout-and-lifecycle)):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)
