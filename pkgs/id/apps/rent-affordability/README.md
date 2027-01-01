# Rent Affordability & Deposit Planner

[Open Rent Affordability](https://id-launchpad.developing-today.workers.dev/try/#rent-affordability) or enter `rent 60000 30 1 200 400`. A $60,000 yearly income at the 30% rule gives a $1,500.00 monthly rent ceiling ($60,000 x 30% / 12). The move-in total for that rent with a 1-month deposit and $200 of fees is $3,200.00 (first month + deposit + fees), and saving $400 a month reaches it in 8 months.

Enter yearly income in dollars (0.01-999999.99), a whole rent-rule percentage (1-100), a deposit in whole months of rent (0-12), fees in dollars (0-999999.99), and a monthly saving in dollars (0.01-999999.99). The ceiling rounds down to the cent; the savings timeline rounds up to whole months. Add extra deposit months if your lease also prepays the last month.

Use `example` for the sample; `reset` keeps your setup (see challenge mode). Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

## Challenge mode

Type `challenge` for a 5-round arcade game with escalating scenarios dealt from the session seed: a rent ceiling, a move-in total, months to save, then exact-to-the-cent move-in totals. The view shows a `GOAL:` line, score/lives/streak/wins/hints, a `DANGER:` line on your last life, and a state-aware `Buttons:` row of exact command tokens (`challenge example help reset` idle, `hint help quit reset` mid-round, `next challenge help quit reset` after a set) that work typed verbatim. Answer each round with `answer <amount>` or a bare amount; a correct answer scores 100 x round plus a 25-point-per-streak bonus, a wrong answer costs 50 points and one of 3 lives, and finishing (or losing) the set gives a grade (S/A/B/C/D/F; a flawless set scores 1750). `hint` gives the formula only -- never an intermediate amount -- costs 30 points, is capped at 3 per set, and any cost you cannot pay from points earned this set becomes debt that later correct answers pay off first, so hints and wrong guesses are never free and no escape refunds them: the hint/debt tab survives retrying, `reset`, a fresh `challenge`, and `quit`-then-`challenge` alike, until correct answers pay the debt and a won set's `next` refreshes the hint allowance. While a round is active the calculator and workspace (including undo/redo and exports) are locked and their results masked, so they cannot answer for you; invalid commands and extra words get a loud `ERROR:` and cost nothing. `next` after a win banks your score into a harder set; `next` after a loss retries the set at the banked score with new numbers (debt and hints used carry over); `reset` keeps your calculator setup, workspace and banked score and restarts the set with new numbers; `quit`/`off` ends the game and also advances the numbers (the board does not repeat after 8 advances, and escalation past the set-lift cap advances the seed too), so revealed answers never replay. Challenge state is encoded in the snapshot as a canonical `challenge <set> <round> <score> <lives> <streak> <wins> <banked> <phase> <hints> <debt> <seed>` suffix (a bare `seed <n>` while idle with a nonzero seed, or `seed <n> <hints> <debt>` while an idle hint/debt tab is outstanding), so snapshots round-trip mid-game, older snapshot forms still restore, and inconsistent/forged suffixes (including more net score than the wins so far can earn) are rejected; the calculator itself is unchanged.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Platforms & build

Declared in `app.toml` (`id = "rent-affordability"`, `name = "Rent Affordability"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/rent-affordability"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/rent-affordability-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc:87` returns `wants = |_model| "{}"`).
- **Build & test:** All three build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) are standalone build scripts. From the repository root inside `nix develop ./pkgs/id`:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/rent-affordability/core/main.roc  # 47 inline expect checks in core/App.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/rent-affordability/program/build.sh   # outputs program/rent-affordability.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/rent-affordability/web/build.sh       # outputs web/rent-affordability-web.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/rent-affordability/stdio/build.sh     # outputs stdio/rent-affordability-stdio
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1
  (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`,
  `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports
  `web_error_ptr` / `web_error_len`) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & Callbacks (`core/App.roc`)**: declares `wants = |_model| "{}"`
  (`core/App.roc:86-87`), matching `purity = "pure"` and `permissions = []`
  in `app.toml` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol);
  exports `program` (`L22`), `stdio_program` (`L29`), `layout` (`L121-122`),
  `records` (`L127-128`), `snapshot` (`L502-503`), and `restore` (`L526-527`).
- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) (`purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:87` and 47 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T08:08:00Z` / `2026-12-31T02:08:00-06:00` (base commit `8e0c3a05e225ea5a866f67e709eb91af882052bb`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "rent-affordability"`, `name = "Rent Affordability"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/rent-affordability"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/rent-affordability-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source parity (`core/App.roc`, 1,628 lines; 47 inline `expect` checks at `L1080-1615`):** `title = "Rent Affordability"` and `app_id = "rent-affordability"` (`L81-82`), `program` (`L22`), `stdio_program` (`L29`), `wants = |_model| "{}"` (`L86-87`), `records` (`L127-128`), `web/build.sh` emits `rent-affordability-web.wasm`, and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` match declared entrypoints.
- **Discrepancies:** None (0 code-level drift).
