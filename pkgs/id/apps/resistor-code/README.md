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

`challenge` starts an arcade-quarter quiz: 9 seeded, deterministic rounds escalating from 4-band (level 1, rounds 1–3) to 5-band (level 2, rounds 4–6) to SMD/EIA-96 codes (level 3, rounds 7–9), with 3 lives and a goal of 600 points. `challenge 42` picks the seed explicitly; plain `challenge` starts seed 1 first, then the next seed each time. The view always shows the declared button row `[Challenge] [Hint] [Next] [Help]`, and during a game a live `Score / Goal / Streak / Level / Round / Lives` line, the current marking to decode, and a danger warning on your last life.

- `answer <value>` (alias `guess`) — tolerant parsing: `answer 4700`, `answer 4700 ohm`, `answer 4700Ω`, `answer 4.7k`, `answer 4k7`, `answer 1M` and `answer 2.3meg` all work (`k`/`K` kilo, `M`/`m` mega). A correct answer scores 100/150/200 by level plus a streak bonus (10 per streak, capped at 50) and advances; a wrong answer costs a life and resets the streak; an unparseable answer costs nothing. Answers are checked against the same decode helpers as `bands4`/`bands5`/`smd`/`eia96`, so they are exact.
- `hint` — narrows the value to its decade range with a level tip, for 25 points (never below 0; repeating the same round's hint is free).
- `next` — skip the round (the answer is revealed, streak resets), or, after the game ends, start the next seed.
- `restart` — retry the current seed from round 1.

You win by finishing round 9 with at least 600 points; you lose by running out of lives or finishing below the goal. Decoding/encoding during a game leaves the challenge state untouched.

## Hosts and checks

`app.toml` declares `id = "resistor-code"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/resistor-code`.

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and input:** `default_surface = "semantic"`, `line_mode = true`
- **Web bundle:** `web/resistor-code-web.wasm`
- **Purity and permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:32` returns `wants = |_model| "{}"`)

Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which is the canonical command that produced the result, so restoring it replays the decode exactly. While a challenge is running (or finished) the snapshot instead takes the additive form `challenge-state <seed> <round> <score> <lives> <streak> <mode> <hinted> [saved command]`, with the question re-derived from the seed and round on restore; snapshots from before challenge mode (a bare decode command, or empty) restore exactly as before, and aliases like `guess` are never stored.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory (`core/App.roc` contains 80 `expect` checks):

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
