# Velvet Twenty-One

Five hands a shoe, starting with ten fictional play chips. Finish the
shoe above the target — 10 chips on shoe 1 — to win it; exactly the
target is a draw, below it a loss, and falling below the stake ends
the shoe early. **n** then continues with chips and the W/L/P record
carrying over: winning escalates (stake one chip higher — 2, then 3,
then 4… — target five chips higher — finish above 10, then 15, then
20… — and from shoe 2 the dealer hits soft 17), drawing retries the
same shoe on the same terms, and losing eases to the shoe below
(floor shoe 1) so a loss never raises the bar into a death spiral;
continuing needs enough chips to cover the next stake, otherwise
only **reset** remains. The final grade is S at target+10 or more, A
at target+6, B above target, C on target, D within four below, F
below that — pressing the bet (below) makes S reachable in a shoe: a
pressed double wins eight chips and a pressed natural six on shoe 1.
**reset** starts a fresh session — shoe back to the start, same seed
setup, shuffle stream advanced so you never replay the identical
cards — but it is not free: each reset costs a starting chip (9, 8,
7, then a floor of 6) and caps the grade (B after any reset, C after
three), so dodging a bad hand or cycling for a kind shuffle cannot
farm an S/A; those need a no-reset session.

Commands (case-insensitive, whitespace ignored, full words like
`bet`/`hit`/`stand`/`double`/`surrender`/`next` also work): **b**
before a deal toggles pressing the bet to twice the base stake for
that one hand (you must cover the pressed stake; it falls back to
1x after the hand, and double/surrender/natural payouts scale with
it); **x** deals, then hits; **z** stands; **d** doubles the stake
and takes exactly one final card (first two cards only, and you
must cover twice the stake); **s** surrenders a fresh two-card hand
for half the stake, rounded up. The view head shows the W/L/P
record (and reset count once nonzero), the GOAL line shows the pace
(net chips still needed and hands left, or the lead to defend), and
settlement status reports both totals. The last view line is a
verbatim, state-aware `Buttons: [x] [b] [reset]`-style row naming
exactly the commands available right now — tap/click a cell or type
the same command. Anything else (junk, extra arguments like
`hit me`, a command that is not available now, an off-row tap) is a
loud `ERROR` in the view and changes nothing.

An ace counts as eleven when possible, otherwise one; soft totals are
labelled. Face cards and T count ten. C, D, H and S mean clubs,
diamonds, hearts and spades. A two-card 21 (a natural) pays 3:2 —
stake plus half the stake, rounded down — unless both sides have it,
which pushes. Either natural ends the hand immediately. The dealer
stands on every 17 on shoe 1 and hits soft 17 from shoe 2 up; the
dealer's draws are forced by that rule alone (no peeking at your
cards), and only the dealer's first card is visible during your
turn — the hole card appears in neither the view nor the records
until the hand settles. A regular win gains the stake, a
loss costs it and a tie changes nothing. There is no split or
insurance. Chips change at settlement; each hand uses a fresh 52-card
deck.

The saved input sequence can reconstruct the entire session using the
`V1` snapshot format in `game/Game.roc` (13 to 4096 UTF-8 bytes
encoding the offset seed and the canonical logbook of successful
commands, with bet logged as `b` and reset as `r`; restore accepts
only a log that replays to itself, so forged or non-canonical
snapshots fall back to `init(0)`. Legacy V1 snapshots still restore;
an old log's `n`/`r` replay under the current easing/reset-cost
rules, so their state may differ from the day they were saved).

All chips are fictional, local to the run and have no monetary value.
There are no purchases or external services. The seeded sequence is
reproducible from the snapshot, so treat a snapshot as the whole game
state, not a secret.

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and verified against `game/Game.roc`, the platform adapters, [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md):

- **Identity & genres:** `id = "velvet-twenty-one"`, `name = "Velvet Twenty-One"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/velvet-twenty-one"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/velvet-twenty-one-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`; `wants : Model -> Str` / `wants = |_m| "{}"` at `game/Game.roc:393-394`, wired into `Game.program` at `game/Game.roc:19-29`, per [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) and [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol); 33 inline `expect` checks)
- **Adapter bindings & build scripts:** `program/main.roc` binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and `web/main.roc` binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) exporting `Game.program` (`game/Game.roc:19-29`); `stdio/main.roc` binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) exporting `Inspect.stdio(Game.program)` via `id-midway-kit` (driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)). All three `build.sh` scripts delegate to `scripts/build-midway.sh` and reject arguments with exit `2`.

## Tests and builds

From the repository root, through Fleet (each build script delegates to `scripts/build-midway.sh`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/velvet-twenty-one/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/velvet-twenty-one/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/velvet-twenty-one/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/velvet-twenty-one/stdio/build.sh
```
