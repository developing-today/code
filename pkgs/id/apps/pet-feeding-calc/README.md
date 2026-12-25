# Pet Feeding & Dose Calculator

Enter `feed 7 300 2` for a daily food amount: a 7 kg pet on food with 300 kcal per 100 g, fed under a 2%-of-body-weight rule, gets a daily energy allowance of 140 kcal (10 kcal per kg per percent point), which is 140 × 100 / 300 = 47 g of food per day, shown step by step. (The example inputs deliberately match no challenge job, so the example can never leak a job answer.)

Enter `dose 10 5` for a weight-based dose: 10 kg at 5.0 mg per kg is a 50.0 mg total dose. Doses are arithmetic only — the app always shows "confirm any dose with your vet" framing and never recommends a medication or rate. All arithmetic is exact fixed-point integer arithmetic, rounded once at display. Invalid entries leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over — reset clears the calculator (or restarts the current challenge set from its banked score) while preserving workspace presets/history and the seed variant. Commands are case-insensitive in their first two tokens (`Challenge`, `CHALLENGE`, `[challenge]`, `preset SAVE x`, `pin A` all work; preset names keep their case), and every rejected command answers with a free, explanatory `NOTICE:` and changes nothing. Each host uses the same pure Roc program (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, 36 inline `expect` checks in `core/App.roc`) declared in `app.toml` (`id = "pet-feeding-calc"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`) across all eight declared platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, web adapter route `/pet-feeding-calc`, and `wasm_bundle = "web/pet-feeding-calc-web.wasm"`. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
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
grade marks (per set: S ≥ 1700, A ≥ 1400, B ≥ 1000, C below), a
`DANGER:` line on the last try or last life, and a declared,
state-aware `Buttons:` row — idle `Buttons: [Challenge] [Next]
[Example] [Help]`, mid-job `Buttons: [Answer] [+] [-] [+10] [-10]
[Hint] [Undo] [Score] [Quit] [Help]` (spent hints and unavailable
undo are omitted rather than dead), and after a win or loss `Buttons:
[Next] [Challenge] [Quit] [Example] [Help]`. Every label works typed
exactly, in any case, in the text box and the terminal; the Panel
actions carry the same labels and commands.

Answer exactly with `answer <n>` (or a bare number, or set a pick with
`+`/`-`/`+10`/`-10` then `answer`); too low falls short and too high
overshoots. A miss costs 10 points (never below the banked floor) and
a try; three tries per job, three lives per set, streak bonuses, and
three staged `hint`s per job that shave 15 points each off the award
(spent hints are not repeated). `undo` takes back one move for 25
points, at most 3 times per set, and only when the restored score
sits above the banked floor — so a miss or hint cannot be undone for
free in a loop. Clearing all 8 jobs wins the set; losing all 3 lives
loses it, and both endings show the final grade. `next` after a win
banks the score into a harder set (weight and density lift, and the
percent rule rises every four sets, so it never goes flat), after a
loss it retries the same set from the banked score, and `reset`
restarts the current set from the banked score keeping workspace and
seed; `challenge` after a win or loss starts a fresh campaign and
says the old score is cleared. `quit`/`off` returns to the calculator.

The host seed picks one of five job variants (seed 0 is the original
table), so memorised answers do not carry across seeds. Mid-job the
calculator, `example` and workspace are locked and masked — they
cannot answer the job, and trying them is a free `NOTICE:` rejection
that costs no try; after a win or loss, using the calculator clears
the campaign, but a rejected command never does.

A running or finished campaign is carried in the snapshot as a
trailing `game ...` record (level, score, lives, tries, pick, hints,
streak, status, undo state, set, banked score, undos spent, seed
variant). Legacy calculator snapshots (`feed ...`, `dose ...`, `ws1`
workspace records) and the older 18- and 20-word `game` records
restore unchanged, with newer fields defaulted. Forged `game` records
are bounded to reachable states — score between the banked floor and
banked + 1980 (a perfect set), banked at most 1980 per completed set,
status consistent with lives/tries/level/streak, and a bounded undo
state — and anything outside that falls back to the initial state.
