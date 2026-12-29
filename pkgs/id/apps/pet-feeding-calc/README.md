# Pet Feeding & Dose Calculator

Enter `feed 7 300 2` for a daily food amount: a 7 kg pet on food with 300 kcal per 100 g, fed under a 2%-of-body-weight rule, gets a daily energy allowance of 140 kcal (10 kcal per kg per percent point), which is 140 × 100 / 300 = 47 g of food per day, shown step by step. (The example inputs deliberately match no challenge job, so the example can never leak a job answer.)

Enter `dose 10 5` for a weight-based dose: 10 kg at 5.0 mg per kg is a 50.0 mg total dose. Doses are arithmetic only — the app always shows "confirm any dose with your vet" framing and never recommends a medication or rate. All arithmetic is exact fixed-point integer arithmetic, rounded once at display. Invalid entries leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over — reset clears the calculator (or restarts the current challenge set from its banked score, rerolled and priced as below) while preserving workspace presets/history, the seed variant and any debt. Commands are case-insensitive in their first two tokens (`Challenge`, `CHALLENGE`, `[challenge]`, `preset SAVE x`, `pin A` all work; preset names keep their case), and every rejected command answers with a loud, free, explanatory `ERROR:` and changes nothing. Each host uses the same pure Roc program (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, 43 inline `expect` checks in `core/App.roc`) declared in `app.toml` (`id = "pet-feeding-calc"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`) across all eight declared platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, web adapter route `/pet-feeding-calc`, and `wasm_bundle = "web/pet-feeding-calc-web.wasm"`. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands from the repository root in the pinned ID build environment:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/pet-feeding-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pet-feeding-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pet-feeding-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pet-feeding-calc/stdio/build.sh
```

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `feed 7 300 2` or `dose 10 5`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header (falling back to the initial state on malformed snapshots). Terminal output via `stdio_view` is escape-free ASCII wrapped to at most 78 columns.

## Challenge mode

Type `challenge` (aliases `play`/`start`/`begin`) for the 8-job arcade
challenge: exact whole grams of food per day for eight escalating pets
(weight, food density and percent rule given; allowance is 10 kcal per
kg per percent point). The view always shows a `GOAL:` line with the
grade marks (per set: S ≥ 1700, A ≥ 1400, B ≥ 1000, C ≥ 600, D ≥ 300,
F below — every band is reachable), `SCORE:`/`GRADE:`/`DEBT:` lines, a
`DANGER:` line on the last try or last life, and a declared,
state-aware `Buttons:` row — idle `Buttons: [Challenge] [Next]
[Example] [Help]`, mid-job `Buttons: [Answer] [+] [+10] [Hint] [Score]
[Quit] [Help]` at pick 1 (the `[-]`/`[-10]` buttons appear once the
pick can move down, and spent hints, capped-debt hints, unavailable
undo and ceiling pick moves are omitted rather than dead), and after
a win or loss `Buttons: [Next] [Challenge] [Quit] [Example] [Help]`.
Every label works typed exactly, in any case, in the text box and the
terminal; the Panel actions carry the same labels and commands.

Answer exactly with `answer <n>` (or a bare number, or set a pick with
`+`/`-`/`+10`/`-10` then `answer`); too low falls short and too high
overshoots. A miss costs 10 points (never below the banked floor) and
a try; three tries per job, three lives per set, and streak bonuses.
Three staged `hint`s per job each add 15 **debt**, paid out of later
awards; debt survives reset, quit, calculator use and snapshot
restore (capped at 1980, and hints stop at the cap), so hinting then
failing, resetting or quitting is never free. `undo` takes back one
move for 25 points, at most 3 times per set, only when the restored
score sits above the banked floor, and restores the debt of that
moment too — so a miss, hint or debt-paying answer cannot be undone
for free in a loop. Losing a life reveals the exact answer for those
figures but **rerolls the pet and figures** (attempt salt), so the
revealed answer is stale. Clearing all 8 jobs wins the set; losing
all 3 lives loses it, and both endings show the final grade. `quit`/
`off` mid-job is a **forfeit**: a recorded loss with 50 debt added,
never an escape from a losing set; quit after a win or loss leaves
to the calculator with debt carried and the next jobs rerolled.

`next` after a win banks the score into a harder set (weight and
density lift, and the percent rule rises every four sets, so it never
goes flat); after a loss it retries the same set at the same
difficulty from the banked score, with rerolled jobs. `reset`
restarts the current set from the banked score with rerolled jobs —
priced at 50 debt when restarting a live or won set, free of extra
debt after a loss — keeping workspace, seed and debt; `challenge`
after a win or loss starts a fresh, rerolled campaign and says the
old score is cleared (debt still carries).

The host seed picks one of five job variants (seed 0 is the original
table) and the attempt salt rerolls jobs after every life loss,
reset, forfeit exit, retry and fresh campaign (attempt 0 is the
legacy table), so memorised answers do not carry across seeds or
replays. Mid-job the calculator, `example` and workspace are locked
and masked — they cannot answer the job, and trying them is a free
`ERROR:` rejection that costs no try; after a win or loss, using the
calculator clears the campaign but preserves debt and rerolls the
next jobs, and a rejected command never changes anything.

A running or finished campaign is carried in the snapshot as a
trailing `game ...` record (level, score, lives, tries, pick, hints,
streak, status, undo state, set, banked score, undos spent, seed
variant, plus additive attempt/debt — and previous debt when nonzero
— appended only when nonzero, so clean debt-free snapshots stay
byte-identical to the older record). An idle model carrying debt or
a reroll emits a status-0 `game` record so exits cannot erase them.
Legacy calculator snapshots (`feed ...`, `dose ...`, `ws1` workspace
records) and the older 18- and 20-word `game` records restore
unchanged, with newer fields defaulted. Forged `game` records are
bounded to reachable states — score between the banked floor and
banked plus the most earnable before that level (1980 only for a
win), banked at most 1980 per completed set, status consistent with
lives/tries/level/streak, attempt and debt capped, an exact idle
shape for status-0 records, and a bounded undo state at this or the
previous level — and anything outside that falls back to the initial
state.

## Manifest & Platforms

`app.toml` declares `[app]` (`id = "pet-feeding-calc"`, `name = "Pet Feeding & Dose Calculator"`,
`version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`),
`[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`,
`route = "/pet-feeding-calc"`), and `[platforms]` (`supported = ["roc-world", "roc-web-wasm",
"roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/pet-feeding-calc-web.wasm"`,
`purity = "pure"`, `permissions = []`). `core/App.roc:37` defines `wants = |_model| "{}"` and
contains 43 inline `expect` checks. All three build scripts (`program/build.sh`, `web/build.sh`,
and `stdio/build.sh`) are standalone build scripts.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/pet-feeding-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pet-feeding-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pet-feeding-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pet-feeding-calc/stdio/build.sh
```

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
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol))**:
  [`core/App.roc`](core/App.roc) (lines 36–37) implements `wants = |_model| "{}"`,
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).
