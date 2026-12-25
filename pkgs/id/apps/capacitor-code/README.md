# Capacitor and Inductor Code Decoder

Enter `cap 104K` to decode a three-digit capacitor code: the first two digits are the mantissa and the third is the power-of-ten multiplier in picofarads, so `104` is 10 × 10^4 pF = 100 nF, and the optional trailing uppercase letter is the EIA tolerance (`F` = +/-1%, `G` = +/-2%, `J` = +/-5%, `K` = +/-10%, `M` = +/-20%, `Z` = +80%/-20%). Enter `ind 221` to decode an inductor code the same way in microhenries: `221` is 22 × 10^1 = 220 uH.

Codes are exactly three digits plus one optional uppercase tolerance letter (lowercase tolerance letters are rejected). Capacitors format exact multiples of 1,000,000 pF as `uF` and exact multiples of 1,000 pF as `nF` (otherwise `pF`); inductors format exact multiples of 1,000 uH as `mH` (otherwise `uH`). Inputs are single-line and limited to 160 UTF-8 bytes (multiline input is rejected). Invalid entries leave the previous decoding intact.

## Code challenge game

Type `play` to start an 8-round campaign. Each round shows a target component — kind, value (pF/nF/uF or uH/mH), and tolerance — and you answer with the code that produces it, either `answer 104K` or a bare `104K` (`guess` works too). Rounds escalate: capacitor multipliers grow and tolerances tighten (including the asymmetric `Z` marking), and the last two rounds switch to inductors. The targets are 10 nF unmarked, 4700 pF +/-5%, 220 nF +/-10%, 1 uF +/-20%, 68 nF +/-1%, 22 uF +80%/-20%, then a 220 uH inductor unmarked and a 10 mH inductor +/-10%.

- An exact value **and** tolerance clears the round and scores `100 × round + 25 per spare try + 10 × streak − 15 per hint used`. A wrong answer costs 10 points (score floors at 0) and one of 3 tries, with too-high / too-low feedback (or "value exact, but tolerance is wrong"). The last try is flagged `DANGER`. Running out of tries costs one of 3 lives and retries the round, revealing the code; running out of lives ends the campaign. Clearing round 8 wins.
- `hint` (or `clue`) reveals the code stepwise — mantissa, then multiplier digit, then tolerance letter (or that there is none) — up to 3 hints per round, each taking 15 points off that round's award.
- `undo` takes back one move (an answer or a hint, including a winning or losing one). Invalid answers do not spend a try.
- `next` (also `play`/`start`/`begin`/`again`) starts a fresh campaign when idle, won, or lost; it is refused mid-round. `score` reports score/round/lives/tries/streak, and `quit` (or `stop`) leaves the game, keeping any decoding.
- The decoder (`cap`/`ind`/`example`) is paused during a round so trial decodings cannot bypass the tries; it works as before whenever no round is running. The view always ends with the button row `[Play] [Hint] [Undo] [Next] [Reset]`.

## Commands and snapshots

- `cap <code>` — decode a 3-digit capacitor code (with optional uppercase EIA tolerance letter).
- `ind <code>` — decode a 3-digit inductor code (with optional uppercase EIA tolerance letter).
- `play` / `next` — start (or restart) the 8-round challenge.
- `answer <code>` or a bare `<code>` — answer the current round (`guess` also works).
- `hint` — reveal the next part of the code, at 15 award points.
- `undo` — take back one game move.
- `score` — show campaign score, round, lives, tries, and streak.
- `quit` — leave the game, keeping any decoding.
- `example` — load `cap 104K`.
- `reset` — clear the decoding and any campaign back to the initial prompt.
- `help` — display usage help and the sample command.

`snapshot` is additive and backward-compatible: with no game running it saves exactly the legacy `cap <code>` or `ind <code>` in plain text (or an empty string when unset). A running or finished campaign appends a `game …` record (round, score, lives, tries, hints, streak, status, plus the one-step undo state), or stands alone as `game …` when there is no decoding. `restore` replays legacy `cap `/`ind ` snapshots exactly as before, restores `game …` and combined `<cap|ind> <code> game …` snapshots after range-validating every field, and falls back to the initial empty state for anything else.

## Platforms and manifest

Declared in `app.toml` (`id = "capacitor-code"`, `version = "0.1.0"`, web adapter route `/capacitor-code`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/capacitor-code-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
