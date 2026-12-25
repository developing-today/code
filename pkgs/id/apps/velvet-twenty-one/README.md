# Velvet Twenty-One

Five hands a shoe, starting with ten fictional play chips. Finish the
shoe above the target — 10 chips on shoe 1 — to win it; exactly the
target is a draw, below it a loss, and falling below the stake ends
the shoe early. **n** then starts the next shoe with chips carrying
over, the stake one chip higher (2, then 3, then 4…) and the target
five chips higher (finish above 10, then 15, then 20…), so a fat
bankroll carried over is not already a win. The final grade is S at
target+10 or more, A at target+6, B above target, C on target, D
within four below, F below that. **reset** starts a fresh session —
bankroll and shoe back to the start, same seed setup, but the shuffle
stream advances so you never replay the identical cards.

Commands (case-insensitive, whitespace ignored, full words like
`hit`/`stand`/`double`/`surrender`/`next` also work): **x** deals,
then hits; **z** stands; **d** doubles the stake and takes exactly
one final card (first two cards only, and you must cover twice the
stake); **s** surrenders a fresh two-card hand for half the stake,
rounded up. The last view line is a verbatim, state-aware
`Buttons: [x] [reset]`-style row naming exactly the commands
available right now — tap/click a cell or type the same command.
Anything else (junk, a command that is not available now, an off-row
tap) is a loud `ERROR` in the view and changes nothing.

An ace counts as eleven when possible, otherwise one; soft totals are
labelled. Face cards and T count ten. C, D, H and S mean clubs,
diamonds, hearts and spades. A two-card 21 (a natural) pays 3:2 —
stake plus half the stake, rounded down — unless both sides have it,
which pushes. Either natural ends the hand immediately. The dealer
stands on every 17, including soft 17, and only the dealer's first
card is visible during your turn. A regular win gains the stake, a
loss costs it and a tie changes nothing. There is no split or
insurance. Chips change at settlement; each hand uses a fresh 52-card
deck.

The saved input sequence can reconstruct the entire session using the
`V1` snapshot format in `game/Game.roc` (13 to 4096 UTF-8 bytes
encoding the offset seed and the canonical logbook of successful
commands, with reset logged as `r`; restore accepts only a log that
replays to itself, so forged or non-canonical snapshots fall back to
`init(0)`, and legacy V1 snapshots without `r` restore as before).

All chips are fictional, local to the run and have no monetary value.
There are no purchases or external services. The seeded sequence is
reproducible from the snapshot, so treat a snapshot as the whole game
state, not a secret.

## Platforms and capabilities

Declared in `app.toml` (`id = "velvet-twenty-one"`, `name = "Velvet Twenty-One"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`):

- Program & web interface: `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/velvet-twenty-one"`
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/velvet-twenty-one-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/velvet-twenty-one/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 26 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
