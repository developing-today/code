# Programmer calculator (`calc-prog`)

Second app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app (`version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` in `core/App.roc` with 57 inline `expect` checks) declaring all eight surfaces in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, route `/calc-prog`, and `wasm_bundle = "web/calc-prog-web.wasm"`.

The register is a bit pattern 8, 16, 32 or 64 bits wide. Every operation wraps modulo 2^width, like a fixed-width machine integer. The value is shown in DEC, HEX, OCT and BIN at once, and `signed` reads the same bits as two's complement.

## Commands

Numbers accept decimal (optionally negative), `0x` hex, `0o` octal and `0b` binary, with `_` separators. Commands are case-insensitive and accept `[bracketed]` labels and aliases (see Challenge mode).

- `set <n>`: load the register
- `and <n>`, `or <n>`, `xor <n>`, `not`
- `add <n>`, `sub <n>`, `mul <n>`, `neg`: wrapping arithmetic
- `shl <k>`, `shr <k>`, `rol <k>`, `ror <k>`: shifts and rotations (`shr` is arithmetic when signed)
- `flip <bit>`: toggle one bit
- `swap`: reverse the byte order within the width
- `width 8|16|32|64`: change the width (the value is truncated)
- `signed`, `unsigned`: change how DEC reads the bits
- `clear`: set the register to 0

128-bit widths and the IEEE-754 float inspector from the research brief are not in this slice.

## Build and test

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
printf 'width 8\nset 0x81\nrol 1\n' | ./stdio/calc-prog-stdio
```

## Challenge mode

`challenge` starts a seeded 5-round campaign over the register (seed 0 keeps the original targets: `0xA5` at width 8 finishing with flip/xor/or, then signed, 16-bit, wrapping-add and byte-swap rounds; any other seed shifts every target deterministically). Winning round 5 completes the campaign and grades it (S at 800+, A 700+, B 550+, C 400+, D 200+, else F; a flawless campaign banks 875); `next` then continues into endless rounds with fewer lives (2 from round 6, 1 from round 11).

Use the register freely, then `check` submits it. A wrong check costs one of 3 lives and says what mismatched (width, signedness, value, direct-set taint, or finishing move), with a `DANGER` warning on the last life. A direct `set`/`clear` onto the target does not count, and neither does a no-change move (`or 0`, `add 0`, `shl 0`): the required finishing operation must really construct the target, though setting a non-target start recovers. `hint` gives a tiered clue (method, starting value, exact finish; max 3 per round) and each tier costs 25 points from that round's award, so a hint is never free even at score 0. Winning banks 100 + 25 per remaining life minus hint costs (floor 25). `next` escalates after a win and retries after a loss for -50; `challenge` during a campaign is refused instead of wiping the score, and `reset` restarts the campaign while keeping the width/signed/seed setup.

The view declares a state-aware verbatim button row for the default-controls deck — `Buttons: [challenge] [help] [reset]` before a campaign, `Buttons: [check] [hint] [help] [reset]` during a round (the hint button disappears once hints are spent), `Buttons: [next] [help] [reset]` after a win/loss/completion — listing only commands that do something right now. The text box and Quake terminal drive the same commands: case, `[brackets]`, a leading `/` and aliases (`submit`, `clue`, `continue`, `again`, `load`, `toggle`, `byteswap`, `clr`, `?`) all canonicalise to the same verbs. Unknown, empty, malformed or argument-misplaced commands are refused with a message naming the problem and change nothing.

Challenge state is in records (round/score/lives/state/hints/grade) and snapshots. Snapshots are additive: legacy snapshots without a seed, and with the old 4-field game string, still restore as calculator-plus-challenge; implausible challenge state (round 0, forged score/lives, unknown state) is discarded rather than trusted, with the calculator itself preserved.
