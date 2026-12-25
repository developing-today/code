# Stair Stringer Calculator

Enter `calc` followed by the total rise in millimetres, the step count and the going in millimetres. For example, `calc 2600 13 250` plans a staircase with a 2,600 mm total rise over 13 steps: each step rises 200 mm, the total run is 250 × 12 = 3,000 mm (the top step is the landing), the stringer length is √(2600² + 3000²) ≈ 3,970 mm, and the comfort value 2R + G is 650 mm — the top of the usual 600 to 650 mm comfort range.

The total rise must divide evenly by the step count so every step is identical. Total rise 100 to 10,000 mm, steps 2 to 100, going 100 to 600 mm. Invalid entries leave the previous plan intact and name the problem: which field is out of range, a missing/extra argument, an unknown command, or a total rise that does not divide evenly by the step count.

## Challenge

Type `challenge` (aliases `play`, `game`) to start an eight-round arcade game drawn from the calculator's own math, escalating from riser height and step/tread counts through the 2R+G comfort rule, total run and an exact stringer length, then reversing comfort and run to recover the going. Answer each round with a bare number or `answer <n>` (alias `guess <n>`; an exact integer, in millimetres where the prompt says so — a non-numeric answer is named and leaves the round open), then type `next` (aliases `go`, `continue`) to advance — skipping an unanswered round is not allowed. Correct answers earn 100–450 points by round plus a streak bonus of 25 points per consecutive win; a wrong answer costs up to 50 points (the message states the actual deduction) and one of three lives, with a `DANGER` warning on the last life. `hint` (alias `clue`) costs 30 unbanked points once per round (repeat hints are free, and a hint is refused by name when the unbanked score cannot pay) and gives the formula plus a range containing the answer. `bank` (aliases `cash`, `cashout`) locks the current score into a banked total that penalties and hints cannot touch and that carries across runs, alongside a best total; `takeback` (alias `take-back`) undoes your last answer — restoring score, streak, wins and lives, even reviving a finished run — for 25 points, twice per run, but not after `next` or `bank`. Finishing with at least five wins is a `WIN`, anything else `GAME OVER (LOSE)`, with a grade from S (eight wins) to F. After game over, `next` banks any unbanked score and starts a harder run at the next level — larger dimensions and 25 extra points per round, with level 9 the cap (a fresh master run, named as such) — while `challenge` retries at level 1; mid-run `challenge` refuses by name so a stray press cannot wipe a score, and `restart` is the explicit abandon back to level 1 (banked points kept). The view shows a goal/score/banked/best line and a `[Challenge] [Hint] [Next] [Bank] [Takeback] [Help] [Reset]` button row, every button giving named feedback in every state; the calculator and workspace keep working during and after a game, snapshots round-trip an in-progress challenge (including first-pass `ss2` envelopes) while legacy `calc ...` snapshots restore exactly as before.

## Workspace & ASCII Diagram

This `featured` utility includes `id-utility-kit` workspace support:

- Built-in stair presets: `templates`, `template <name>` (`deck`, `storey`, `compact`, `garden`, `attic`, `tall`)
- Saved presets: `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`
- History & undo/redo: `history`, `history clear`, `undo`, `redo`
- Pin & side-by-side compare: `pin a`, `pin b`, `pin a <seq>`, `pin b <seq>`, `pin clear`, `compare`
- Escape-free ASCII stair profile diagram (`<= 78` cols): `diagram` (alias `ascii`)
- Exports: `export csv`, `export md`, `export json`, `export graph`

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. Declared in `app.toml` (`id = "stair-stringer"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, route `/stair-stringer`, `wasm_bundle = "web/stair-stringer-web.wasm"`): `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`; 38 inline `expect` checks). A host can save the canonical snapshot string, which restores strictly and falls back to the initial state on malformed input.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
