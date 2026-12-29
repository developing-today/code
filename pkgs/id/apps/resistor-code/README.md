# Resistor Code

Decode resistor markings into exact values, and encode a value back into colour bands. All arithmetic is exact integer math on milliohms — no floating point anywhere.

```text
bands4 yellow violet red gold   →  Resistance: 4700 Ω, Tolerance: ±5%
bands5 brown black black brown brown
                                →  Resistance: 1000 Ω, Tolerance: ±1%
bands6 orange orange black black brown red
                                →  Resistance: 330 Ω, Tolerance: ±1%, Tempco: 50 ppm/K
smd 473                         →  Resistance: 47000 Ω
eia96 01B                       →  Resistance: 1000 Ω, Tolerance: ±1%
encode 4700                     →  bands4 yellow violet red gold
```

Commands:

- `bands4` / `bands5` / `bands6` — colour names in band order. Digit colours are black, brown, red, orange, yellow, green, blue, violet, grey and white; the multiplier may also be gold (×0.1) or silver (×0.01). The tolerance band accepts brown 1%, red 2%, green 0.5%, blue 0.25%, violet 0.1%, grey 0.05%, gold 5%, silver 10% or none 20%. The sixth band is the temperature coefficient (black 250, brown 100, red 50, orange 15, yellow 25, blue 10, violet 5 ppm/K).
- `smd 473` — three-digit SMD code: two significant digits and a power of ten. SMD decodes report the standard ±5% class tolerance.
- `eia96 01B` — EIA-96 code: digits 01–96 select the E96 significand, the letter scales it (A ×1, B ×10, C ×100, D ×1k, E ×10k, F ×100k, X ×0.1, Y ×0.01, Z ×0.001). EIA-96 decodes report ±1%.
- `encode 4700` / `encode 4.7` — the exact four-band code (with a gold tolerance band) for a value that is two significant digits times a power of ten, from 0.1 Ω up to just under 1,000,000,000 Ω. Values with no exact code are refused, never rounded.

Invalid entries leave the previous result intact. Use `example` to try it and `reset` to start over.

## Challenge mode

`challenge` starts an arcade-quarter quiz: 9 seeded, deterministic rounds escalating from 4-band (level 1, rounds 1–3) to 5-band (level 2, rounds 4–6) to SMD/EIA-96 codes (level 3, rounds 7–9), with 3 lives. **GOAL: score 600+ points by the end of round 9**; winning raises the tier, so the next game's goal is 750, then 900, and so on (capped at tier 6). `challenge 42` picks the seed explicitly at tier 0; plain `challenge` starts from the host/setup seed (seed 1 if none), and after a finished game it advances like `next`. The view always shows a GOAL line and a declared, state-aware button row — `Buttons: [Challenge] [Example] [Help] [Reset]` when idle, `Buttons: [Answer] [Hint] [Next] [Restart] [Help]` during a round (`[Hint]` disappears once the hint cap is spent), `Buttons: [Next] [Restart] [Help] [Reset]` after the game — and every label works typed verbatim, capitalised, bracketed or bare (commands are canonicalised for case, brackets and aliases like `guess`/`skip`/`play` before anything is stored). During a game the view also shows a live `Score / Goal / Streak / Level / Round / Lives` line (plus debt when owed), points still needed, the current marking, a `DANGER:` line on your last life or when the goal falls out of reach, and a grade (S/A/B/C/D/F) at completion. Empty commands, unknown verbs and extra words (like `hint please`) fail loudly with an `ERROR:` message and change nothing; there is no undo, and hints/skips are never refunded.

The decode/encode calculator, `example`, and the worked examples in `help` are **locked while a round is live** — the prompt names the very bands or code you would type, so decoding it would print the exact answer for free — and any saved decode result is hidden until the game ends. Typing `challenge` mid-round is likewise refused rather than wiping score, lives or debt.

- `answer <value>` (alias `guess`) — tolerant parsing: `answer 4700`, `answer 4700 ohm`, `answer 4700Ω`, `answer 4.7k`, `answer 4k7`, `answer 1M` and `answer 2.3meg` all work (`k`/`K` kilo, `M`/`m` mega). A correct answer scores 100/150/200 by level plus a streak bonus (10 per streak, capped at 50), paid against any debt first, and advances; a wrong answer costs a life and resets the streak; an unparseable answer costs nothing but says so loudly. Answers are checked against the same decode helpers as `bands4`/`bands5`/`smd`/`eia96`, so they are exact.
- `hint` — narrows the value to its decade range with a level tip (never the exact value), for 25 points, at most once per round and 3 times per seed. Any part you cannot pay becomes debt taken off future points, so a hint at score 0 is never free; debt and the hint count survive `restart`/`reset` and clear only on a fresh seed after a finished game. Repeating the same round's hint re-shows the paid hint.
- `next` — skip the round for 75 points (debt if you cannot pay, streak resets, the answer is **not** revealed, so skipping to the high-value rounds or harvesting a seed cannot pay), or, after the game ends, start the next seed — at a higher tier/goal after a win, the same tier after a loss.
- `restart` — reshuffle to the next seed at the same tier, keeping debt and hints used, so memorised or probed answers do not replay and the hint bill cannot be shed.
- `reset` — never wipes setup: idle it clears the decode but keeps seed/tier/debt/hints; during or after a game it restarts on a fresh seed keeping tier, debt and hints.

You win by finishing round 9 at or over the goal with no debt; you lose by running out of lives or finishing under the goal. Both endings show the final score and grade and offer `next`/`restart`/`reset`.

## Hosts and checks

`app.toml` declares `id = "resistor-code"`, `name = "Resistor Code"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"` (`source = "program/"`), and `[interfaces.web] mode = "adapter"` at route `/resistor-code`.

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and input:** `default_surface = "semantic"`, `line_mode = true`
- **Web bundle:** `web/resistor-code-web.wasm`
- **Purity and permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:32-33` returns `wants = |_model| "{}"`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))

Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which is the canonical command that produced the result, so restoring it replays the decode exactly. While a challenge is running (or finished) the snapshot instead takes the additive form `challenge-state <seed> <round> <score> <lives> <streak> <mode> <hinted> <tier> <hints> <debt> [saved command]`, with the question re-derived from the seed and round on restore; snapshots from before challenge mode (a bare decode command, or empty) and the earlier 7-field challenge form restore exactly as before (tier 0, no debt), and aliases like `guess` are never stored. `challenge-state` is a snapshot format, not a typed command, and restore bounds every field to states real play can reach (score no more than earlier rounds could earn, a win only at round 9 at/over goal with no debt), so a forged snapshot cannot mint a win.

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 160 `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/resistor-code/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/resistor-code/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/resistor-code/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/resistor-code/stdio/build.sh
```

## Host ABI & Platform Contracts

- **Core entrypoint & purity:** [`core/App.roc`](core/App.roc) exports `App.program` (`core/App.roc:18`) and `App.stdio_program` (`core/App.roc:25`) with `wants = |_model| "{}"` (`core/App.roc:32-33`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).
- **Host adapters:** `program/main.roc` ([`roc-world`](../../examples/roc-world/ABI.md)) and `web/main.roc` ([`roc-web-wasm`](../../examples/roc-web-wasm/ABI.md), bundle `web/resistor-code-web.wasm`) bind `App.program`; `stdio/main.roc` ([`roc-stdio`](../../examples/roc-stdio/README.md), driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) binds `App.stdio_program`.
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/resistor-code"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `semantic` surface (`line_mode = true`).
