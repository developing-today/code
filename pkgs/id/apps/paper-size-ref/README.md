# Paper, Photo & Ring Size Reference

Enter `paper A4` for paper dimensions: A4 is 210 × 297 mm, which is 8.27 × 11.69 in. The paper table covers the ISO 216 A series (`A0`–`A6`) and the North American sheets (`letter`, `legal`, `tabloid`) at their exact inch definitions, so letter converts to exactly 8.50 × 11.00 in. Enter `photo 4x6` for standard print sizes (`4x6`, `5x7`, `8x10`), shown in inches and millimetres. Commands and size names are case-insensitive in any mixture of cases (`Paper a4`, `PAPER Letter`, `PaPeR lEtTeR`, `Photo 4X6` all work). Enter `ring 7` for a ring size (`3` to `13` in `0.5` half-size steps): US 7 is 54.4 mm in circumference, 17.3 mm inside diameter, EU size 54.

Inch values are computed from the millimetre dimensions (inches = mm / 25.4) in exact integer arithmetic, rounded once at display. Ring circumference follows the standard US sizing progression (about 2.55 mm per size, anchored at US 7 = 54.4 mm). This is a size reference only; comparing a specific image's print layout and crop lives in `print-fit`. Invalid entries leave the previous result intact.

## Size Quiz

Enter `play` for a 6-round multiple-choice quiz drawn from this app's own size data (A-series dimensions and halving, Letter vs A4, Legal/Tabloid, photo prints, what fits inside A4). **GOAL: answer round 6 correctly with a life to spare** — a wrong final answer loses the quiz even with lives left. Answer with `answer <1-4>` or a bare `1`–`4`. Later rounds pay more points, streaks add a bonus, and wrong answers cost one of your 3 lives, with a `DANGER` warning at one life left; the view always shows `GOAL`, `SCORE`, and `GRADE` lines. The reference utility (including `example`) is locked while a quiz is running, and any previous lookup is hidden until the quiz ends, so it cannot give answers away. `hint` buys a clue once per round for 30 points per campaign level: points pay first and any shortfall becomes debt (capped at 300 points per campaign level), so a round-1 hint is buyable on credit but never free; `undo` only hides a paid hint without refunding it (`hint` then re-shows it free that round) — answers are final, so undo never refunds points or lives, un-reveals an answer, or resurrects a finished quiz. Debt is paid off by points earned before they reach the score, counts against the grade, and survives `quit`, `reset`, and snapshot restore. Quitting or resetting a running quiz forfeits it: a recorded loss plus 100 points of debt per campaign level, so neither escapes a loss; quitting a finished quiz returns to the reference utility, keeping campaign, attempt, and debt. Winning or losing earns a grade (S/A/B/C/D/F, all reachable at every campaign); after a win `next` starts a harder campaign (tougher table from campaign 2, double-or-more points, pricier hints, 2 lives from campaign 3, capped at campaign 9), and after a loss `next` or `play` retries the same campaign with no added debt. Every restart of the same campaign runs on a rotated attempt: the host seed, campaign, and attempt rotate the question order and the seed plus attempt rotate the option order (attempt 1 is the legacy set), so no memorised answer sequence carries across seeds, campaigns, or retries. The view declares state-aware controls as exact command strings, e.g. `Buttons: [play] [paper A4] [photo 4x6] [ring 7] [help]` when idle and `Buttons: [1] [2] [3] [4] [hint] [quit]` mid-quiz (`[hint]` appears only when a hint can actually be bought or re-shown, `[undo]` only while a paid hint is showing). `reset` restarts the current campaign without wiping your reference lookup, campaign, seed, or debt. Every rejected command is a loud `ERROR:` that changes no game state.

## Manifest and protocol contract

From [`app.toml`](app.toml) and `core/App.roc`:

- **App ID / Name / Version / Route**: `paper-size-ref` / `Paper, Photo & Ring Size Reference` / `version = "0.1.0"` / `/paper-size-ref`
- **Genres & Program**: `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`
- **Mode & Surface**: `[interfaces.web] mode = "adapter"`, `default_surface = "semantic"`, `line_mode = true`
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web bundle**: `web/paper-size-ref-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`app.toml:22-23`)
- **Wants & Records**: `wants = |_model| "{}"` (`core/App.roc:32-33`, no host capabilities requested); `records = |model| Panel.records(panel(model))`
- **Commands & Input limit**: `paper <size>`, `photo <size>`, `ring <us-size>`, `play`, `answer <1-4>` (or bare `1`–`4` while playing), `hint` (30 points per campaign level, shortfall on capped debt), `undo` (hides a paid hint only), `next`, `quit` (forfeits a running quiz as a recorded loss plus debt; returns to the utility from a finished quiz), `help`, `example` (`paper A4`, locked mid-quiz like the other reference lookups), and `reset` (restarts the campaign on a rotated attempt, keeping the reference lookup, campaign, seed, and debt; resetting a running quiz forfeits it). Commands and size names are case-insensitive in any mixture of cases. Single-line input is capped at `400` UTF-8 bytes (`Commands.read(raw, 400)`); longer lines return `"ERROR: Use at most 400 UTF-8 bytes. Enter help for an example."`.
- **Snapshot & Restore**: seed-0 utility-only models snapshot as the plain-text command string (`Str.join_with(model.words, " ")`), and legacy `"paper "` / `"photo "` / `"ring "` snapshots restore game-off. Otherwise `snapshot` emits a `quiz3|...` record carrying the words, message, full game state (including undo state), and the seed, which `restore` round-trips exactly; clean, debt-free, first-attempt models keep that byte-identical `quiz3` form, while attempt/debt/losses/hint-bought ride in additive fields appended after the seed in a `quiz4|...` record. Legacy `quiz2|...` records (no seed field) still restore with seed 0, and legacy `quiz3|...` records with attempt/debt/losses zero. Restore validates the record before trusting it — exact part count, canonical numbers (no leading zeros)/booleans, a real reference lookup, exact score caps, lives/streak/round consistency, canonical cleared undo state, debt/attempt bounds, and a message consistent with the phase and grade — and anything forged or malformed falls back to `init(0)`.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. `core/App.roc` contains 66 `expect` tests.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory:

```sh
roc check core/App.roc
roc check core/main.roc
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Or from the repository root via `nix develop ./pkgs/id --command`:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/paper-size-ref/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/paper-size-ref/core/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/paper-size-ref/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/paper-size-ref/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paper-size-ref/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paper-size-ref/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` at `core/App.roc:8-18`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program` at `core/App.roc:8-18`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:20-29`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & Host Wants**: `app.toml:22-23` declares `purity = "pure"` and
  `permissions = []`, matching `core/App.roc:32-33` (`wants = |_model| "{}"`; no
  host subscriptions or outbound requests) per
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
  and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `paper-size-ref` Roc Plaza app (`pkgs/id/apps/paper-size-ref`, manifest tracked by [`roc_app_census.py`](../../scripts/roc_app_census.py)) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (patch-series handoff follows the [Patch-Series Exchange Contract (`r3`)](../../../../doc/living/patch-series-exchange.md#the-published-folder-layout-and-lifecycle)):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T02:00:41Z` (`origin/main` `d1184387a266`, producer `Gemini`, reconciled README `expect` count to `66` at `b0d0a6e4e58a`; 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                                | Verified source / contract alignment                                                                                                                                                                                                     |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "paper-size-ref"`, `name = "Paper, Photo & Ring Size Reference"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`                                                    | Matches `app_id = "paper-size-ref"` (`core/App.roc:94`) and directory `pkgs/id/apps/paper-size-ref/`.                                                                                                                                    |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                                | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:18`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/paper-size-ref.wasm`.  |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/paper-size-ref"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/paper-size-ref-web.wasm`.                                |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/paper-size-ref-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `App.stdio_program` (`core/App.roc:25`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/paper-size-ref-stdio`. `core/App.roc` has 66 inline `expect` checks (`L951-1325`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                      | `wants = \|_model\| "{}"` (`core/App.roc:32-33`) declares no host subscriptions or capability requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                     |
