# Dipole and Antenna Lengths (dipole-antenna)

A dipole and antenna length calculator (`0.1.0`) for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26023).

- **Manifest (`app.toml`)**: `default_surface = "semantic"`, `line_mode = true`, `route = "/dipole-antenna"` (`interfaces.web.mode = "adapter"`), `wasm_bundle = "web/dipole-antenna-web.wasm"`, `purity = "pure"`, `permissions = []`.

The app is pure and exact. Every length is a Roc `Dec` worked out from the speed of light, 299792458 m/s, so a 50 MHz half wave is exactly 2.99792458 m. Results are shown in m, cm or mm, rounded half up to three decimals.

## Commands

| Command             | Effect                                                       |
| ------------------- | ------------------------------------------------------------ |
| `dipole f= [vf=]`   | A half-wave dipole's total length and the length of each leg |
| `vertical f= [vf=]` | A quarter-wave vertical's element                            |
| `folded f= [vf=]`   | A folded dipole's length, the same half wave as a dipole     |
| `wave f=`           | The free-space wavelength                                    |
| `save`              | Keep the current result in the saved list (50 at most)       |
| `clear`             | Forget the current result (saved entries are kept)           |
| `play` / `next`     | Start the challenge campaign / restart it after it ends      |
| `answer <n>`        | Answer the live challenge job (or move the pick, see below)  |
| `hint`, `score`     | Take a staged hint, or show the campaign state               |
| `undo`              | Take back a pick move (`+` / `-`) only                       |
| `reset`             | Restart the campaign, keeping the calculator setup           |
| `help`, `quit`      | Show the commands, or end the session / leave the campaign   |

A frequency takes a unit, `Hz`, `kHz`, `MHz` or `GHz` in either case, from 1 kHz to 300 GHz. A bare number is MHz, so `f=50` and `f=50MHz` are the same.

The velocity factor `vf=` shortens each element for the wire's end effect. It must be above 0 and at most 1, and it defaults to 0.95, the usual figure for bare wire.

## Examples

```text
dipole f=50MHz              -> total=2.848 m leg=1.424 m
vertical f=70MHz vf=0.97    -> element=1.039 m
folded f=21MHz              -> total=6.781 m
wave f=10MHz                -> wavelength=29.979 m
```

A refused command changes nothing and says why, for example `ERROR: vf=1.2 must be above 0 and at most 1` or `ERROR: f=500Hz is below 1 kHz`. Stray words and parameters are refused too: calculator commands take only `f=` (and `vf=` except on `wave`), each at most once, and the other commands take no extra words.

## Records and saves

Records carry the current input and result, the saved list, the journal and the step count. While a challenge round is live those calculator fields are blanked in records (and hidden in the view), so earlier calculations cannot be read back as an oracle; they return when the round ends.

A snapshot holds the current input, the saved inputs and the journal, never a result. A restore works every result out again from its input. It refuses a snapshot whose input no longer computes or that holds more than 50 saved entries, and starts empty instead. Campaign state rides in an additive `; game ...` suffix whose last field is the seed offset; legacy snapshots without it (or with the older 8- or 17-field suffix) restore unchanged, and impossible campaign states (for example a score no campaign could have reached) are refused.

## Manifest & Platforms

Declared in `app.toml` (`id = "dipole-antenna"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web adapter route `/dipole-antenna`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/dipole-antenna-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 57 `expect` checks)

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/dipole-antenna/core/main.roc
bash apps/dipole-antenna/program/build.sh
bash apps/dipole-antenna/web/build.sh
bash apps/dipole-antenna/stdio/build.sh
```

The `program/`, `web/` and `stdio/` adapters each wrap `core/App.roc`.

## Challenge mode

Type `play` for an 8-round arcade challenge over this calculator's own
maths: each round asks for an exact whole-number answer (a dipole,
vertical, folded-dipole or wavelength result rounded to a whole cm or
metre). The seed rotates the job order, so campaigns do not all run in
the same sequence. Answer with `answer <n>` (or `guess <n>` / a bare
number), or move the pick with `+`/`-` (or `up`/`down` by 10) and
commit with `answer`. Rounds 1-5 allow three tries and rounds 6-8 only
two; three lives a campaign. The award is 50 + 25 per round + 25 per
unused try + 10 per streak - 15 per hint, a miss costs 10 points plus
5 per round past the first (floored at 0), and a finished campaign is
graded S/A/B/C/D for a win or F for a loss. Three staged hints per job
give the method, the substitution and a range - never the exact value -
and hints stay spent across a life loss; a failed round never reveals
its answer. `undo` takes back a pick move only: hints and guesses
reveal information, so they stand, and a finished campaign cannot be
resurrected. `score` shows the campaign state, `next` restarts after a
win or loss, `reset` restarts at any time, and `quit` leaves; all of
them keep the saved entries and journal, and using the calculator after
a win or loss keeps the finished campaign until you move on. GOAL lines
state the job and DANGER lines flag the last try, the last life and the
final round. The calculator (and `save`/`clear`) pauses while a job is
live, and the current result, saved entries and journal are hidden
until the round ends. Campaign state cannot be typed in as a command.

The declared button row is state-aware and verbatim - for example
`Buttons: [Play] [Save] [Clear] [Help] [Reset]` when idle and
`Buttons: [Answer] [+] [-] [Hint] [Score] [Quit] [Reset]` during a
round (with `[Undo]` appearing after a pick move and `[Hint]`
disappearing once hints are spent). The matching Panel actions, the
text box and the Quake terminal all drive the same commands; bracketed
labels (`[Play]`, `[+]`), either case and aliases (`start`, `clue`,
`guess`, `more`/`less`, `enter`) canonicalise to the same words.
