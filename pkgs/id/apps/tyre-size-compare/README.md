# Tyre Size Comparator

Enter `compare` followed by width, aspect ratio and rim diameter for the current tyre, then the same for the new tyre, then a speed in km/h. For example, `compare 225 65 17 235 60 17 100` compares 225/65R17 (146.2 mm sidewall, 724.2 mm overall diameter) with 235/60R17 (141.0 mm sidewall, 713.8 mm diameter): the new tyre is 10.4 mm smaller, so at 100 km/h indicated the actual speed is 98.5 km/h, a −1.4% change.

Widths 100 to 400 mm, aspect ratios 20 to 90, rims 10 to 30 inches, speeds 1 to 300 km/h. All arithmetic is integer tenths of a millimetre. Single-line commands are bounded to 300 UTF-8 bytes (`core/App.roc`), and invalid entries leave the previous comparison intact.

## Challenge

Type `challenge` (aliases `play`, `game`, `start`, `retry`, `restart`) for an eight-round arcade mode built on the same diameter/sidewall/speedometer math: each round asks which tyre is taller overall, which has the taller sidewall, or whether actual speed beats the indicated speed after a swap — answer `a` or `b` (bare, uppercase, or `answer a|b`; extra words and invalid picks are named NOTICE refusals, never silently ignored, and command words are case-insensitive). The GOAL is to win at least five rounds with a life to spare. Margins shrink every round and again per level (level 3+ uses the tightest scenario set, max level 9), and the variant — derived from the init seed and advancing every run — swaps A/B and shifts both rims and the speedo speed, so a memorised answer string does not carry over. Correct answers earn escalating points (100–450 at level 1, level bonus capped) plus a streak bonus; wrong answers cost escalating points (50–225) and one of three lives, with a DANGER warning on the last life. The calculator (compare/example/samples/presets/history/pin/export/redo) is paused during a run with a NOTICE, so the tool cannot be used as an oracle for the round in play. `hint` is capped at three per level, costs 30/60/90 pts, is never free (refused when the score cannot pay), resets your streak, halves a hinted win, and gives the formula plus a coarse range for A only, so it never reveals the pick. `next` (aliases `continue`, `go`) advances after answering; `undo`/`takeback` only reopens a wrong answer once per level — the life is restored but the penalty stands and the replayed round is spoiled (no points or win credit), so the revealed verdict cannot be converted into a win. `bank` (alias `cash`) opens only when the run finishes — score plus 25 pts per remaining life moves to a bank that carries across levels, so easy early rounds cannot be cashed and replayed. `quit` and restart forfeit unbanked score but preserve your level, bank and calculator setup (restart never drops you back to level 1); `reset` wipes everything except the seed. Finishing with at least five wins and a life to spare is a WIN, otherwise GAME OVER, graded S/A/B/C/D/F by wins (8/7/6/5/3–4/0–2, docked one band per two hints); after WIN/GAME OVER, `next` banks any unbanked score and starts a harder level. The GOAL/score/bank line and a state-aware `Buttons:` row (`Buttons: [challenge] [help] [reset]` idle, `Buttons: [answer a] [answer b] [hint] [quit] [help]` in play, `Buttons: [next] [quit] [help]` after answering, `Buttons: [next] [bank] [challenge] [help] [reset]` when done) are identical in the panel, text and terminal views, every label typed verbatim (e.g. `[answer a]`) works, and no row declares a dead button for its state. Every refusal carries a `NOTICE:` prefix. Snapshots taken mid-challenge wrap the plain `compare` snapshot in a `ts4` envelope carrying the game state (including bank/best-streak/hints/variant/runs/spoiled/undos/seed) and are consistency-checked on restore, so a hand-edited snapshot cannot claim unearned wins, lives, score or bank; older `ts3`/`ts2` envelopes and plain legacy snapshots restore with newer fields defaulted.

## Platforms and capabilities

Declared in [`app.toml`](app.toml):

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
roc test core/main.roc        # 42 expect checks in core/App.roc
bash program/build.sh         # builds program/tyre-size-compare.wasm
bash web/build.sh             # builds web/tyre-size-compare-web.wasm
bash stdio/build.sh           # builds stdio/tyre-size-compare-stdio
# From the repository root:
python3 -I pkgs/id/scripts/roc_app_census.py --check --app tyre-size-compare
```

## Host ABI & Platform Contracts

`tyre-size-compare` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/tyre-size-compare"`, `wasm_bundle = "web/tyre-size-compare-web.wasm"`):

- **`roc-world`** ([`program/main.roc`](program/main.roc) -> `App.program` at `core/App.roc:20` via `Panel.keep_status`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for native/host execution and semantic/text protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** ([`web/main.roc`](web/main.roc) -> `App.program` at `core/App.roc:20`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/tyre-size-compare`.
- **`roc-stdio`** ([`stdio/main.roc`](stdio/main.roc) -> `App.stdio_program` at `core/App.roc:27`): Exposes the line-mode stdio entrypoint directly from `App.stdio_program`.

### Capabilities & Wants Contract

- **Manifest declaration ([`app.toml`](app.toml))**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` ([`core/App.roc`](core/App.roc), lines `34-35`)**: `wants = |_model| "{}"` emits an empty capability request object on every state under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across [`app.toml`](app.toml) and Roc bindings with zero runtime ABI drift observed.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.
