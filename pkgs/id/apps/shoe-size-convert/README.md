# Shoe & Clothing Size Converter

Enter `shoe men 9` to convert a US men's shoe size: US men's 9 is UK 8.5, EU 42.5 and JP 27.0 cm. Enter `shoe women 8` for women's sizes: US women's 8 is UK 6.0, EU 39.0 and JP 24.5 cm. Enter `clothing M` for letter sizes: M is US M, UK M, EU 48 and JP L.

The conversions use the standard published table anchors, exact in tenths of a size: men's UK = US − 0.5, EU = US + 33.5, JP = US + 18.0 cm; women's UK = US − 2.0, EU = US + 31.0, JP = US + 16.5 cm. This app carries apparel size tables only; physical-unit conversion with dimension checking lives in `calc-units-fx`.

## Validation & limits

Each command must be a single line of at most 400 UTF-8 bytes. Invalid entries leave the previous result intact.

- `shoe men <us>`: US sizes `5` to `16` in `0.5` steps.
- `shoe women <us>`: US sizes `4` to `13` in `0.5` steps.
- `clothing <letter>`: `S`, `M`, `L`, `XL`, or `XXL` (EU 46/48/50/52/54; JP M/L/XL/XXL/3XL); the letter is case-insensitive and canonicalised to uppercase (`clothing xl` stores as `clothing XL`). Command keywords and aliases are likewise case-insensitive and canonicalised everywhere (buttons, text box, terminal); preset names keep their case.

## Charts and workspace commands

In addition to `shoe`, `clothing`, `example`, `help`, and `reset`, `core/App.roc` implements reference charts and `Workspace` commands:

| Command                                                         | Effect                                                                                             |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `chart shoe men` / `chart shoe women` / `chart clothing`        | Show the full men's shoe, women's shoe, or clothing conversion chart                               |
| `preset save\|load\|del <name>` / `preset defaults` / `presets` | Manage saved presets or load the 4 featured presets (`men-9`, `women-8`, `men-10.5`, `clothing-m`) |
| `history` / `history clear`                                     | View or clear recent conversion history                                                            |
| `pin a\|b [seq]` / `pin clear` / `compare`                      | Pin the current or sequenced entry to slot A/B and compare side by side                            |
| `undo` / `redo`                                                 | Step backward or forward through workspace state                                                   |
| `export csv\|md\|json\|graph`                                   | Export workspace history in CSV, Markdown, JSON, or graph format                                   |

## Challenge arcade

Type `challenge` (alias `play`/`start`) to start a 6-round size campaign computed from the converter's own tables; the host seed (`seed % 11`) shifts every posed size, so set 1 is not one memorisable answer key (seed 0 keeps the original sizes). The view always declares a state-aware `Buttons:` row whose labels work verbatim in the state that shows them: idle `Buttons: [Challenge] [Example] [Help] [Reset]`, live round `Buttons: [Hint] [Restart] [Help] [Reset]` (`[Hint]` only while a hint can actually be bought), between rounds `Buttons: [Next] [Restart] [Help] [Reset]`, finished `Buttons: [Next] [Challenge] [Restart] [Help] [Reset]`. A `GOAL:` line (win 4+ of 6 in set 1, 5+ from set 2) with set/round/score/streak/tries/W-L stays visible throughout, with a `DANGER:` line while idle or a run is active. Every refusal is loud (`ERROR:`/`DANGER:`) and changes no game or calculator state. Each round poses a concrete scenario — for example, round 1 asks for the EU size of a US men's 9, and round 6 inverts an EU men's size back to US — and you play it with `answer <size>` (alias `guess`, for example `answer 42.5`). You get 3 tries per round paying 100/60/30 points plus a streak bonus of 25 points per consecutive win already banked (a perfect run scores 975). A wrong try breaks the streak and shows a `DANGER` warning; the third wrong try loses the round, costs up to 50 points (the message states the amount actually deducted), and reveals the correct answer; a malformed answer is free. `hint` (alias `clue`) reveals the conversion formula for the live round for 30 points in set 1 (40 in set 2, 50 from set 3), once per round, and is refused with an `ERROR:` notice and no charge while your score is under the cost, so it is never free. `next` (alias `continue`) advances after a verdict (it also starts a run from idle, and warns instead of skipping a live round). Win at least 4 of 6 rounds to WIN the campaign, otherwise you LOSE; either way you get a grade: S/A/B/C/D for 6/5/4/3/fewer wins. After a WIN, `next` escalates for real: fresh sizes, 5+ wins needed from set 2, pricier hints, and only 2 tries per round from set 3. After a LOSS, `next` retries the same set at the same difficulty instead of escalating a beaten player. `challenge` restarts set 1; mid-run `challenge` is refused rather than silently abandoning the run. `restart` replays the current set and `reset` clears the run, both preserving the calculator words and the whole workspace (presets, history, pins). While a run is active — between rounds included — the converter, charts, workspace lookups, and `example` are locked and the previous conversion output is hidden from the view, so no live or next answer can be looked up or read off a stale result; the setup reappears at the finish or on reset. Every refusal (wrong phase, extra words after a verb, unknown command mid-round) carries an explanatory notice.

Challenge state survives snapshots: an idle seed-0 snapshot keeps the legacy plain-text format exactly (the last accepted `shoe` or `clothing` command), while any other state appends a canonical `#ch round score streak wins losses hints phase hint_used ok tries set variant ~message` tape after the calculator words, which `restore` validates against the reachable state space and replays to rebuild the run exactly, seed variant included: completed rounds must match round/phase, tries must match the verdict and the set's try allowance, a spent wrong try forces the streak it broke, hints cannot exceed rounds that could have bought one, score plus hint spend cannot exceed the best bankable for the win count (975 maximum), and the message is length-capped with no smuggled newlines — forged tapes outside that space restore to the initial state (the earlier tapes without `variant`, and without `tries set`, still restore as seed 0 / set 1). Legacy and malformed snapshots behave as before.

`core/App.roc` includes 41 inline `expect` tests covering conversions, validation, charts, snapshots, workspace commands, and the challenge arcade (start/lock, case-insensitive buttons and aliases, 100/60/30 tries, hints including refusal when unaffordable, seed-variant sizes, snapshot round-trip including the old tapes and forged-tape rejection, WIN and LOSE paths played to completion with setup-preserving reset/restart and no answer leak from a prior conversion, real escalation on a win, same-set retry on a loss, and loud zero-state-change junk refusals).

## Hosts and checks

Use `example` (runs `shoe men 9`), `help`, or `reset` (clears any challenge run, keeps calculator/workspace setup) to start over. A host can save the snapshot string, which stores the last accepted `shoe` or `clothing` command in plain text, plus the `#ch ...` challenge tape when a run is live/finished or the seed variant is non-zero (`restore` replays valid prefixed commands and falls back to the initial state otherwise).

- **Identity & program:** `id = "shoe-size-convert"`, `version = "0.2.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- **Route:** `/shoe-size-convert` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/shoe-size-convert-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` emits `{}`)

From the repository root in the pinned `pkgs/id` Nix development shell (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/shoe-size-convert/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/shoe-size-convert/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/shoe-size-convert/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/shoe-size-convert/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/shoe-size-convert/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/shoe-size-convert/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/shoe-size-convert/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shoe-size-convert/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shoe-size-convert/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app shoe-size-convert
```

## Host ABI & Platform Contracts

- **Canonical ABI & capability specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) ([capability protocol](../../examples/roc-world/ABI.md#capability-protocol)), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI), [roc-stdio/README.md](../../examples/roc-stdio/README.md), and [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) (`wants` capability protocol).
- **Platform bindings**:
  - `program/main.roc` — binds `App.program` (`core/App.roc:9-19`) to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc).
  - `web/main.roc` — binds `App.program` (`core/App.roc:9-19`) to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/shoe-size-convert-web.wasm"`).
  - `stdio/main.roc` — binds `App.stdio_program` (`core/App.roc:21-30`) to [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Manifest & capability parity ([`app.toml`](app.toml) vs [`core/App.roc`](core/App.roc))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []` (`app.toml:22-23`).
  - `wants` (`core/App.roc:67-68`, covered by 41 inline `expect` tests in `core/App.roc`) returns `"{}"` unconditionally (`wants = |_model| "{}"`, wrapped via `Panel.keep_status`), matching `purity = "pure"` and `permissions = []` in `app.toml:22-23` with zero runtime ABI drift.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T15:03:07Z` / `2027-01-01T09:03:07-06:00` (base `2da4429b767b694e5d86818ab4bb768b87b82342`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T15:03:07Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                            | Verified source alignment                                                                                                                                                                            |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "shoe-size-convert"`, `name = "Shoe & Clothing Size Converter"`, `version = "0.2.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]` | Matches `records` (`core/App.roc:82-83`) and directory `pkgs/id/apps/shoe-size-convert/`.                                                                                                            |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                            | `program/main.roc:10` binds `App.program` (`core/App.roc:9-19`, wrapped via `Panel.keep_status`); `program/build.sh` emits `shoe-size-convert.wasm`.                                                 |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/shoe-size-convert"`                                                                                                                     | `web/main.roc:17` binds `App.program` with `wasm_bundle = "web/shoe-size-convert-web.wasm"`; `web/build.sh` checks `wasm_size_budget`.                                                               |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "semantic"`; `line_mode = true`          | `stdio/main.roc:10` binds `App.stdio_program` (`core/App.roc:21-26`); `stdio/build.sh` emits `shoe-size-convert-stdio`. `core/App.roc` has 1,824 lines and 41 inline `expect` checks (`L1271-1816`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                  | `wants =                                                                                                                                                                                             | _model | "{}"` (`core/App.roc:67-68`) matches zero runtime capability requests. |
