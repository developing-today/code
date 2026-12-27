# Dipole and Antenna Lengths (dipole-antenna)

A dipole and antenna length calculator (`0.1.0`) for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26023).

- **Manifest (`app.toml`)**: `default_surface = "semantic"`, `line_mode = true`, `route = "/dipole-antenna"` (`interfaces.web.mode = "adapter"`), `wasm_bundle = "web/dipole-antenna-web.wasm"`, `purity = "pure"`, `permissions = []`.

The app is pure and exact. Every length is a Roc `Dec` worked out from the speed of light, 299792458 m/s, so a 146 MHz half wave is exactly 1.0266865 m. Results are shown in m, cm or mm, rounded half up to three decimals.

## Commands

| Command             | Effect                                                       |
| ------------------- | ------------------------------------------------------------ |
| `dipole f= [vf=]`   | A half-wave dipole's total length and the length of each leg |
| `vertical f= [vf=]` | A quarter-wave vertical's element                            |
| `folded f= [vf=]`   | A folded dipole's length, the same half wave as a dipole     |
| `wave f=`           | The free-space wavelength                                    |
| `save`              | Keep the current result in the saved list (50 at most)       |
| `clear`             | Forget the current result                                    |
| `help`, `quit`      | Show the commands, or end the session                        |

A frequency takes a unit, `Hz`, `kHz`, `MHz` or `GHz` in either case, from 1 kHz to 300 GHz. A bare number is MHz, so `f=146` and `f=146MHz` are the same.

The velocity factor `vf=` shortens each element for the wire's end effect. It must be above 0 and at most 1, and it defaults to 0.95, the usual figure for bare wire.

## Examples

```text
dipole f=146MHz vf=0.95     -> total=97.535 cm leg=48.768 cm
vertical f=446MHz vf=0.97   -> element=16.3 cm
folded f=14.2MHz vf=0.97    -> total=10.239 m
wave f=7.1MHz               -> wavelength=42.224 m
```

A refused command changes nothing and says why, for example `ERROR: vf=1.2 must be above 0 and at most 1` or `ERROR: f=500Hz is below 1 kHz`.

## Records and saves

Records carry the current input and result, the saved list, the journal and the step count.

A snapshot holds the current input, the saved inputs and the journal, never a result. A restore works every result out again from its input. It refuses a snapshot whose input no longer computes or that holds more than 50 saved entries, and starts empty instead.

## Manifest & Platforms

Declared in `app.toml` (`id = "dipole-antenna"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web adapter route `/dipole-antenna`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/dipole-antenna-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 51 `expect` checks)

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

Type `play` for an 8-job arcade challenge over this calculator's own
maths: each job asks for an exact whole-number answer (the calculator's
own result rounded to a whole cm or metre), from a 146 MHz dipole's total
length in cm up to the 915 MHz free-space wavelength. Answer with
`answer <n>` (or `guess <n>` / a bare number), or move the pick with
`+`/`-` and commit with `answer`. Three tries a job, three lives a
campaign; the award is 50 + 25 per level + 25 per unused try + 10 per
streak − 15 per hint, a miss costs 10 points (floored at 0), and three
staged hints are available per job. `undo` takes back one move, `score`
shows the campaign state, `next` restarts after a win or loss, `quit`
leaves, and `reset` clears everything. DANGER warnings flag the last try
or last life. The calculator (and `save`/`clear`) pauses while a job is
live; using it after a win or loss clears the campaign. The button row
`[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]` and matching
Panel actions drive the same commands as the text box and the Quake
terminal. Campaign state rides in a `; game ...` snapshot suffix, so
legacy snapshots restore unchanged, and game rows appear in the
view/records only during or after a campaign.
