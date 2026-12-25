# Tyre Size Comparator

Enter `compare` followed by width, aspect ratio and rim diameter for the current tyre, then the same for the new tyre, then a speed in km/h. For example, `compare 225 65 17 235 60 17 100` compares 225/65R17 (146.2 mm sidewall, 724.2 mm overall diameter) with 235/60R17 (141.0 mm sidewall, 713.8 mm diameter): the new tyre is 10.4 mm smaller, so at 100 km/h indicated the actual speed is 98.5 km/h, a −1.4% change.

Widths 100 to 400 mm, aspect ratios 20 to 90, rims 10 to 30 inches, speeds 1 to 300 km/h. All arithmetic is integer tenths of a millimetre. Single-line commands are bounded to 300 UTF-8 bytes (`core/App.roc`), and invalid entries leave the previous comparison intact.

## Challenge

Type `challenge` (aliases `play`, `game`, `start`, `retry`, `restart`) for an eight-round arcade mode built on the same diameter/sidewall/speedometer math: each round asks which tyre is taller overall, which has the taller sidewall, or whether actual speed beats the indicated speed after a swap — answer `a` or `b` (bare, uppercase, or `answer a|b`; extra words and invalid picks are named, never silently ignored). Margins shrink every round and again per level (level 3+ uses the tightest scenario set). Correct answers earn 100–450 pts plus a streak bonus; wrong answers cost 50 pts and one of three lives (with a DANGER warning on the last life); `hint` costs up to 30 pts once per round, resets your streak, and gives the formula plus size ranges (at 0 pts it honestly charges 0). `next` (aliases `continue`, `go`) advances after answering; `undo`/`takeback` reverts your last answer or hint in the current round, once; `bank` (alias `cash`) cashes out early — score plus 25 pts per remaining life moves to a bank that carries across levels. Finishing (or banking) with at least five wins and a life to spare is a WIN, otherwise GAME OVER, graded S/A/B/C/D/F by wins (8/7/6/5/3–4/0–2); after WIN/GAME OVER, `next` banks any unbanked score and starts a harder level with tighter margins and bigger points. The goal/score/bank line and a state-aware button row (`[Challenge] [Help] [Reset]` idle, `[Answer A] [Answer B] [Hint] [Bank] [Help]` in play, `[Next] [Undo] [Bank] [Help]` after answering, `[Next] [Challenge] [Bank] [Help] [Reset]` when done) are always in the view, and the calculator keeps working during a game. Unknown commands and out-of-range `compare` fields name the offending command/field and value. Snapshots taken mid-challenge wrap the plain `compare` snapshot in a `ts3` envelope carrying the game state (including bank/best-streak/hints/undo); older `ts2` envelopes and plain legacy snapshots restore exactly as before.

## Platforms and capabilities

Declared in `app.toml`:

- Identity & program: `id = "tyre-size-compare"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- Route: `/tyre-size-compare` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "semantic"`, `line_mode = true`
- Web WASM bundle: `web/tyre-size-compare-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Hosts and checks

Use `example` to try it, `help` for usage, and `reset` to start over. `core/App.roc` also includes `id-utility-kit` workspace commands (`samples`, `sample suv-plus1|sedan|truck|winter`, `preset save|load|del <name>`, `presets`, `history [clear]`, `pin a|b [<seq>]|clear`, `compare` with no arguments to compare pinned slots, `undo`, `redo`, and `export csv|md|json|graph`). Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original `compare` inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory (`pkgs/id/apps/tyre-size-compare/`):

```sh
roc test core/main.roc        # 34 expect checks in core/App.roc
bash program/build.sh         # builds program/tyre-size-compare.wasm
bash web/build.sh             # builds web/tyre-size-compare-web.wasm
bash stdio/build.sh           # builds stdio/tyre-size-compare-stdio
```
