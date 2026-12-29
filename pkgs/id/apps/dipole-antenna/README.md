# Dipole and Antenna Lengths (dipole-antenna)

A dipole and antenna length calculator (`0.1.0`) for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26023).

- **Manifest (`app.toml`)**: `default_surface = "semantic"`, `line_mode = true`, `route = "/dipole-antenna"` (`interfaces.web.mode = "adapter"`), `wasm_bundle = "web/dipole-antenna-web.wasm"`, `purity = "pure"`, `permissions = []`.

The app is pure and exact. Every length is a Roc `Dec` worked out from the speed of light, 299792458 m/s, so a 50 MHz half wave is exactly 2.99792458 m. Results are shown in m, cm or mm, rounded half up to three decimals.

## Commands

| Command             | Effect                                                          |
| ------------------- | --------------------------------------------------------------- |
| `dipole f= [vf=]`   | A half-wave dipole's total length and the length of each leg    |
| `vertical f= [vf=]` | A quarter-wave vertical's element                               |
| `folded f= [vf=]`   | A folded dipole's length, the same half wave as a dipole        |
| `wave f=`           | The free-space wavelength                                       |
| `save`              | Keep the current result in the saved list (50 at most)          |
| `clear`             | Forget the current result (saved entries are kept)              |
| `play` / `next`     | Start a campaign / move to the next one after it ends           |
| `answer <n>`        | Answer the live challenge job; bare `answer` commits a set pick |
| `hint`, `score`     | Take a staged hint, or show the campaign state                  |
| `undo`              | Take back a pick move (`+` / `-` / `up` / `down`) only          |
| `reset`             | Forfeit to the next campaign, keeping the calculator setup      |
| `help`, `quit`      | Show the commands, or end the session / leave the campaign      |

A frequency takes a unit, `Hz`, `kHz`, `MHz` or `GHz` in either case, from 1 kHz to 300 GHz. A bare number is MHz, so `f=50` and `f=50MHz` are the same.

The velocity factor `vf=` shortens each element for the wire's end effect. It must be above 0 and at most 1, and it defaults to 0.95, the usual figure for bare wire.

## Examples

```text
dipole f=50MHz              -> total=2.848 m leg=1.424 m
vertical f=70MHz vf=0.97    -> element=1.039 m
folded f=21MHz              -> total=6.781 m
wave f=10MHz                -> wavelength=29.979 m
```

A refused command is a loud `ERROR: ...`, changes nothing (not even the step count), and says why, for example `ERROR: vf=1.2 must be above 0 and at most 1` or `ERROR: f=500Hz is below 1 kHz`. Stray words and parameters are refused too: calculator commands take only `f=` (and `vf=` except on `wave`), each at most once, `answer` takes one number at most and no parameters, a bare answer takes nothing extra, and the other commands take no extra words. Clearing with no result is refused too.

## Records and saves

Records carry the current input and result, the saved list, the journal and the step count. While a challenge round is live those calculator fields are blanked in records (and hidden in the view), so earlier calculations cannot be read back as an oracle; they return when the round ends.

A snapshot holds the current input, the saved inputs and the journal, never a result. A restore works every result out again from its input, and only a clean calculator command recomputes - stray words or parameters in a stored input are refused. It refuses a snapshot whose input no longer computes or that holds more than 50 saved entries, and starts empty instead. Campaign state rides in an additive `; game ...` suffix whose last fields are the seed offset, campaign epoch and difficulty tier (epoch/tier also ride as additive top-level keys while idle); legacy snapshots without it (or with the older 8-, 17- or 18-field suffix) restore as epoch 0 at the base tier, a legacy undo state that is not a plain pick move is dropped rather than resurrecting score or rounds, and impossible campaign states (for example a score, try count or streak no campaign at that tier could have reached) are refused.

## Manifest & Platforms

Declared in `app.toml` (`id = "dipole-antenna"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web adapter route `/dipole-antenna`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/dipole-antenna-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 64 `expect` checks)

## Build and test

From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/dipole-antenna/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/dipole-antenna/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dipole-antenna/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dipole-antenna/stdio/build.sh
```

The `program/`, `web/` and `stdio/` adapters each wrap `core/App.roc`.

## Challenge mode

Type `play` for an 8-round arcade challenge over this calculator's own
maths: each round asks for an exact whole-number answer (a dipole,
vertical, folded-dipole or wavelength result rounded to a whole cm or
metre). Campaigns cannot be farmed by replay: every finished or
forfeited campaign advances the epoch, which selects one of five
frequency sets (the first is the original set) and rotates the job
order, so probing with hints or guesses and then quitting or resetting
lands on new frequencies in a new order. The difficulty tier (0-6,
base 2) rises after a win and falls after a loss: eased tiers grant
extra lives/tries and cheaper hints and misses, hard tiers charge more
and eventually cut lives and tries. Answer with `answer <n>` (or
`guess <n>` / a bare number), or set the pick with `+`/`-` (or
`up`/`down` by 10) and commit it with `answer`; the pick starts unset,
so bare `answer` with no pick is refused instead of committing a trap
1, and a miss clears the pick so it cannot repeat a known-wrong guess.
At the base tier rounds 1-5 allow three tries and rounds 6-8 only two,
with three lives a campaign. The award is 50 + 25 per round + 25 per
unused try (capped at the base allowance, so eased extra tries do not
inflate the grade) + 10 per streak - the tier's hint cost per hint, a
miss costs the tier base plus 5 per round past the first (floored at 0) and says only too low or too high, and a finished campaign is
graded S/A/B/C/D for a win or F for a loss. Three staged hints per job
give the method, the substitution and a range - never the exact value -
and hints stay spent across a life loss; a failed round never reveals
its answer. `undo` takes back a pick move only: hints and guesses
reveal information, so they stand, and a finished campaign cannot be
resurrected. `score` shows the campaign, tier and state, `next` (or
`play`/`reset`) moves to the next campaign after a win or loss,
`reset` forfeits a live campaign to the next one, and `quit` leaves;
all of them keep the saved entries and journal, and using the
calculator after a win or loss keeps the finished campaign until you
move on. GOAL lines state the job and DANGER lines flag the last try,
the last life, the final round and hard tiers. The calculator (and
`save`/`clear`) pauses while a job is live, and the current result,
saved entries and journal are hidden until the round ends. Campaign
state cannot be typed in as a command.

The declared button row is state-aware and verbatim - for example
`Buttons: [Play] [Help] [Reset]` when idle with no result (Save/Clear
appear only when there is a result to act on) and
`Buttons: [+] [Up] [Hint] [Score] [Help] [Quit] [Reset]` at the start
of a round (`[Answer]`, `[-]` and `[Down]` appear once a pick is set,
`[Undo]` after a pick move, and `[Hint]` disappears once hints are
spent). The matching Panel actions, the
text box and the Quake terminal all drive the same commands; bracketed
labels (`[Play]`, `[+]`), either case and aliases (`start`, `clue`,
`guess`, `more`/`less`, `enter`) canonicalise to the same words.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:58-68`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `core/App.roc:58-68`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:70-79`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & Wants (`WANTS_PROTOCOL.md`)**: `core/App.roc:58-68` exports the
  8-field `program` record (`init`, `update`, `view`, `layout`, `records`,
  `wants`, `snapshot`, `restore`) with `wants = |_model| "{}"` (`core/App.roc:135-136`),
  matching `purity = "pure"` and `permissions = []` in `app.toml:22-23` per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (verified by 64 inline `expect` tests in `core/App.roc`).
