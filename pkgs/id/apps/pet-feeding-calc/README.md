# Pet Feeding & Dose Calculator

Enter `feed 10 350 2` for a daily food amount: a 10 kg pet on food with 350 kcal per 100 g, fed under a 2%-of-body-weight rule, gets a daily energy allowance of 200 kcal (10 kcal per kg per percent point), which is 200 × 100 / 350 = 57 g of food per day, shown step by step.

Enter `dose 10 5` for a weight-based dose: 10 kg at 5.0 mg per kg is a 50.0 mg total dose. Doses are arithmetic only — the app always shows "confirm any dose with your vet" framing and never recommends a medication or rate. All arithmetic is exact fixed-point integer arithmetic, rounded once at display. Invalid entries leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, 24 inline `expect` checks in `core/App.roc`) declared in `app.toml` (`id = "pet-feeding-calc"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`) across all eight declared platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, web adapter route `/pet-feeding-calc`, and `wasm_bundle = "web/pet-feeding-calc-web.wasm"`. A host can save the snapshot string, which contains the original inputs in plain text.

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

Plain legacy snapshots (for example `feed 10 350 2` or `dose 10 5`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header (falling back to the initial state on malformed snapshots). Terminal output via `stdio_view` is escape-free ASCII wrapped to at most 78 columns.

## Challenge mode

Type `play` for the 8-job arcade challenge: exact grams of food per day for eight escalating pets (weight, food density and percent rule given; allowance is 10 kcal per kg per percent point). Answer exactly with
`answer <n>` (or a bare number, or set a pick with `+`/`-` then `answer`);
too low falls short and too high overshoots. Three tries per job, three
lives per campaign, streak bonuses, and three staged `hint`s per job that
shave 15 points each off the award. `undo` takes back one move, `next`
restarts after a win or loss (final grade S/A/B/C), and `quit` returns to
the calculator, which is paused mid-job. The declared button row
(`[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]`) and Panel
actions drive the same commands as the text box and terminal. A running
campaign is carried in the snapshot as a trailing `game ...` record;
legacy calculator snapshots restore unchanged.
